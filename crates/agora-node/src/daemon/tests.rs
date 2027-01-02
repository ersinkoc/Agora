use super::*;

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod memory_tests {
    use super::{
        agent_readings, agents_memory, beside_scope, memory_moved, outliving_step, own_part,
        own_scope, scope_namer, AgentId, ScopeMemo, Used,
    };
    use std::collections::{BTreeSet, HashMap};

    fn set(pids: &[u32]) -> BTreeSet<u32> {
        pids.iter().copied().collect()
    }

    /// ADR-0197 (agent-249's read of r1): a process counts as having outlived the agent's tree only once it was outside it at two
    /// readings in a row, so one the agent started between the table's reading and the scope's never counts; a process seen outside
    /// twice does, until it ends.
    #[test]
    fn a_process_outlives_the_tree_only_when_seen_outside_it_twice() {
        // The agent (1) and its tool (2); 3 was started after the table was read.
        let (n, memo) = outliving_step(&set(&[1, 2, 3]), None, || Some(set(&[1, 2])));
        assert_eq!(n, 0, "outside once: not yet");
        // The next table has it in the tree: it never counts.
        let (n, memo) = outliving_step(&set(&[1, 2, 3]), Some(&memo), || Some(set(&[1, 2, 3])));
        assert_eq!(n, 0);
        assert_eq!(
            memo,
            ScopeMemo {
                pids: set(&[1, 2, 3]),
                ..ScopeMemo::default()
            }
        );
        // 4 was left behind by a step that ended: outside at two readings, it counts.
        let (n, memo) = outliving_step(&set(&[1, 2, 3, 4]), Some(&memo), || Some(set(&[1, 2, 3])));
        assert_eq!(n, 0);
        let (n, memo) = outliving_step(&set(&[1, 2, 3, 4]), Some(&memo), || Some(set(&[1, 2, 3])));
        assert_eq!(n, 1);
        // Once 4 ends, nothing outlives.
        let (n, _) = outliving_step(&set(&[1, 2, 3]), Some(&memo), || Some(set(&[1, 2, 3])));
        assert_eq!(n, 0);
        // agent-249's double fork: 2 started 3 and ended; 3 is init's now, outside the tree with no new process in the scope.
        let (_, memo) = outliving_step(&set(&[1, 2, 3]), None, || Some(set(&[1, 2, 3])));
        let mut asked = false;
        let (n, memo) = outliving_step(&set(&[1, 3]), Some(&memo), || {
            asked = true;
            Some(set(&[1]))
        });
        assert!(asked, "an exit reads the table again");
        assert_eq!(n, 0, "outside once: not yet");
        let mut asked = false;
        let (n, _) = outliving_step(&set(&[1, 3]), Some(&memo), || {
            asked = true;
            Some(set(&[1]))
        });
        assert!(asked, "one seen outside once is read again");
        assert_eq!(n, 1, "outside twice: it outlived its parent's run");
    }

    /// ADR-0197 section 6 (agent-249's reads of r1 and r2): a scope whose processes are the very same as at the last reading reuses the
    /// last answer and reads no process table; one with a new process, or one fewer (an exit can move a child out of the tree), reads
    /// it; an unreadable table keeps the last answer and asks again.
    #[test]
    fn the_process_table_is_read_only_when_a_scope_changed() {
        let (_, memo) = outliving_step(&set(&[1, 2, 9]), None, || Some(set(&[1, 2])));
        let (_, memo) = outliving_step(&set(&[1, 2, 9]), Some(&memo), || Some(set(&[1, 2])));
        assert_eq!(memo.confirmed, set(&[9]));
        let (n, steady) =
            outliving_step(&set(&[1, 2, 9]), Some(&memo), || panic!("steady: no table"));
        assert_eq!((n, &steady), (1, &memo));
        let mut fewer = false;
        let (n, _) = outliving_step(&set(&[1, 9]), Some(&memo), || {
            fewer = true;
            Some(set(&[1]))
        });
        assert!(fewer, "fewer: the table is read");
        assert_eq!(n, 1);
        let mut asked = false;
        let (n, unread) = outliving_step(&set(&[1, 2, 9, 10]), Some(&memo), || {
            asked = true;
            None
        });
        assert!(asked, "a new process: the table is read");
        assert_eq!(n, 1, "unreadable: the last answer stands");
        let mut again = false;
        outliving_step(&set(&[1, 2, 9, 10]), Some(&unread), || {
            again = true;
            Some(set(&[1, 2, 10]))
        });
        assert!(again, "and the next reading asks again");
    }

    /// ADR-0197 section 6 (agent-249's read of r1): what one round of readings costs for 10 and 50 agents of 20 processes each,
    /// without scopes and (where systemd's user manager runs) each in a scope named as the node names its agents'. Run by hand:
    /// `cargo test --release -p agora-node --lib -- --ignored --nocapture agent_readings_cost`.
    #[test]
    #[ignore = "a measurement: run by hand in a release build"]
    fn agent_readings_cost() {
        let scopes = std::env::consts::OS == "linux"
            && std::process::Command::new("systemctl")
                .args(["--user", "is-system-running"])
                .output()
                .is_ok_and(|o| !o.stdout.is_empty());
        for scoped in [false, true] {
            if scoped && !scopes {
                continue;
            }
            for n in [10u32, 50] {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let mut kids: Vec<std::process::Child> = (0..n)
                    .map(|i| {
                        let mut argv: Vec<String> = Vec::new();
                        if scoped {
                            argv.extend(
                                ["systemd-run", "--user", "--scope", "--quiet", "--collect"]
                                    .map(String::from),
                            );
                            argv.push(format!(
                                "--unit=agora-agent-{i}-{nanos}-{}-{i}.scope",
                                std::process::id()
                            ));
                            argv.push("--".into());
                        }
                        // Twenty processes each, as ADR-0197 measures.
                        let many =
                            "i=1; while [ $i -lt 20 ]; do sleep 600 & i=$((i+1)); done; wait";
                        argv.extend(["sh", "-c", many].map(String::from));
                        std::process::Command::new(&argv[0])
                            .args(&argv[1..])
                            .spawn()
                            .expect("spawn")
                    })
                    .collect();
                std::thread::sleep(std::time::Duration::from_secs(2));
                let roots: Vec<(AgentId, u32)> = kids
                    .iter()
                    .enumerate()
                    .map(|(i, k)| (AgentId::new(format!("agent-{i}")), k.id()))
                    .collect();
                let mut memos = HashMap::new();
                // t-11929: each round also reads each agent's children, as the node's tick does.
                let mut sampler = crate::agent_resources::Sampler::default();
                let first = std::time::Instant::now();
                let read = agent_readings(&roots, &mut memos, &mut sampler, 0);
                let first = first.elapsed();
                let rounds = 20u32;
                let steady = std::time::Instant::now();
                for round in 1..=rounds {
                    agent_readings(&roots, &mut memos, &mut sampler, u64::from(round) * 10_000);
                }
                let steady = steady.elapsed() / rounds;
                for k in &mut kids {
                    // The shell's `sleep` would outlive it (60 a run, which slows the next run's table walk): end it first.
                    let _ = std::process::Command::new("pkill")
                        .args(["-P", &k.id().to_string()])
                        .status();
                    let _ = k.kill();
                    let _ = k.wait();
                }
                // The shell's `sleep` outlives it in its scope (and holds the test's output open): end each scope this test named.
                if scoped {
                    let units: Vec<String> = (0..n)
                        .map(|i| {
                            format!("agora-agent-{i}-{nanos}-{}-{i}.scope", std::process::id())
                        })
                        .collect();
                    let _ = std::process::Command::new("systemctl")
                        .args(["--user", "stop"])
                        .args(&units)
                        .status();
                }
                // An agent without a scope has a memo too: what its processes used (t-19502).
                let in_scope = memos.values().filter(|m| !m.pids.is_empty()).count();
                println!(
                    "agent_readings n={n} scoped={scoped} (read {} agents, {in_scope} by scope): first round {:.2} ms, \
                     steady round {:.2} ms",
                    read.len(),
                    first.as_secs_f64() * 1000.0,
                    steady.as_secs_f64() * 1000.0
                );
            }
        }
    }

    /// t-19502: what short programs used, one after another, stays in the agent's CPU time after each ended: a build is thousands of them,
    /// and the sum of the processes that live right now forgets every one.
    #[test]
    fn an_agents_cpu_time_keeps_what_its_ended_programs_used() {
        if std::env::consts::OS == "windows" {
            return; // There each agent's job object counts them.
        }
        let busy = "sh -c 'i=0; while [ $i -lt 150000 ]; do i=$((i+1)); done'";
        let mut shell = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("{busy}; {busy}; {busy}; echo done; sleep 60; :"),
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn");
        let pid = shell.id();
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(shell.stdout.take().expect("stdout")),
            &mut line,
        )
        .expect("read");
        let living: f64 = agora_platform::process_tree(pid)
            .expect("tree")
            .iter()
            .filter_map(|p| agora_platform::process_stats(p.pid).ok())
            .map(|s| s.cpu_seconds)
            .sum();
        let whole = agora_platform::process_cpu_usec(pid).expect("cpu");
        let read = agent_readings(
            &[(AgentId::new("agent-1"), pid)],
            &mut HashMap::new(),
            &mut crate::agent_resources::Sampler::default(),
            0,
        );
        let _ = std::process::Command::new("pkill")
            .args(["-P", &pid.to_string()])
            .status();
        let _ = shell.kill();
        let _ = shell.wait();
        assert_eq!(line, "done\n");
        let living = (living * 1000.0) as u64;
        let r = read[0].1;
        assert!(whole / 1000 > living + 50, "{whole} µs, living {living} ms");
        assert!(
            r.cpu_ms + 10 >= whole / 1000,
            "{r:?}: the three used {whole} µs, the living {living} ms"
        );
    }

    /// t-19502: each job outside an agent's scope is compared with itself: one that ends takes nothing from what was counted, nor does it
    /// hide what another used meanwhile.
    #[test]
    fn a_job_outside_the_scope_that_ends_hides_nothing() {
        let jobs = |list: &[((u32, u64), u64)]| {
            list.iter()
                .map(|(k, used)| (*k, [(k.0, *used)].into()))
                .collect()
        };
        let mut u = Used::default();
        u.take(jobs(&[((10, 1), 5_000), ((20, 1), 300)]), |_| None);
        assert_eq!(u.cpu_usec, 5_300);
        u.take(jobs(&[((20, 1), 900)]), |_| None);
        assert_eq!(u.cpu_usec, 5_900, "the long one ended, the other used 600");
        u.take(jobs(&[]), |_| None);
        assert_eq!(u.cpu_usec, 5_900);
        u.take(jobs(&[((20, 7), 50)]), |_| None);
        assert_eq!(u.cpu_usec, 5_950, "the same pid, another process");
    }

    /// t-19502: a process that ended is in its parent's time from then on and not counted again; one that outlived its parent leaves with
    /// its past, and what the others used meanwhile still counts.
    #[test]
    fn a_process_that_leaves_its_part_neither_counts_twice_nor_hides_the_others() {
        let part = |list: &[(u32, u64)]| [((1, 0), list.iter().copied().collect())].into();
        let mut u = Used::default();
        u.take(part(&[(1, 100), (2, 50), (3, 9_000)]), |_| None);
        assert_eq!(u.cpu_usec, 9_150);
        // 2 used 10 more, ended and was collected by 1, which used 5.
        u.take(part(&[(1, 165), (3, 9_000)]), |_| None);
        assert_eq!(u.cpu_usec, 9_165);
        // 3 lives on elsewhere; 1 used 40.
        u.take(part(&[(1, 205)]), |p| (p == 3).then_some(9_500));
        assert_eq!(u.cpu_usec, 9_205);
        // 4 comes, ends and is collected with 700; its pid is another program's by then.
        u.take(part(&[(1, 205), (4, 600)]), |_| None);
        u.take(part(&[(1, 905)]), |_| Some(3));
        assert_eq!(u.cpu_usec, 9_905);
    }

    /// t-19502: a helper agent below another's process counts for itself alone.
    #[test]
    fn a_helper_agent_is_not_counted_for_the_agent_above_it() {
        let p = |pid, ppid| agora_platform::ProcessInfo {
            pid,
            ppid,
            name: String::new(),
        };
        let tree = || vec![p(1, 0), p(2, 1), p(3, 1), p(4, 3), p(5, 4), p(6, 2)];
        let roots = [(AgentId::new("agent-1"), 1), (AgentId::new("agent-2"), 3)];
        let pids = |root, tree| -> Vec<u32> {
            own_part(tree, root, &roots).iter().map(|p| p.pid).collect()
        };
        assert_eq!(pids(1, tree()), [1, 2, 6]);
        assert_eq!(pids(3, vec![p(3, 0), p(4, 3), p(5, 4)]), [3, 4, 5]);
    }

    /// t-19502, on a real user manager: a job the agent starts in a scope of its own is counted beside the agent's scope, its end takes
    /// nothing back, and a process that ended in the agent's scope and was not collected is not counted a second time.
    #[test]
    fn a_job_in_a_scope_of_its_own_is_counted_beside_the_agents_scope() {
        let manager = std::env::consts::OS == "linux"
            && std::process::Command::new("systemctl")
                .args(["--user", "is-system-running"])
                .output()
                .is_ok_and(|o| !o.stdout.is_empty());
        if !manager {
            return;
        }
        let me = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let unit = format!("agora-agent-1-{nanos}-{me}-1.scope");
        let job = format!("agora-test-beside-{nanos}-{me}.scope");
        let scoped = "systemd-run --user --scope --quiet --collect";
        let busy = "i=0; while [ $i -lt 300000 ]; do i=$((i+1)); done";
        // `exec sleep` never collects the shell that was busy before it: that one stays dead in the agent's scope.
        let script = format!(
            "{scoped} --unit={job} sh -c '{busy}; echo job; exec sleep 60' & (({busy}) ; echo dead) & exec sleep 60"
        );
        let mut agent = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("exec {scoped} --unit={unit} sh -c \"$1\""),
                "sh",
                &script,
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn");
        let root = agent.id();
        let mut out = std::io::BufReader::new(agent.stdout.take().expect("stdout"));
        let mut lines = [String::new(), String::new()];
        for l in &mut lines {
            std::io::BufRead::read_line(&mut out, l).expect("read");
        }
        lines.sort();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let roots = [(AgentId::new("agent-1"), root)];
        let mut memos = HashMap::new();
        let mut sampler = crate::agent_resources::Sampler::default();
        let mut read = |at| agent_readings(&roots, &mut memos, &mut sampler, at)[0].1;
        let usage = agora_platform::agent_scope_usage(root);
        let with = read(0);
        // A list of the scope's processes that lacks one (it started just after the list was read): its own word says where it stands.
        let late = beside_scope(
            agora_platform::process_tree(root).expect("tree"),
            &BTreeSet::new(),
            &unit,
        );
        let job_ms = late
            .pids
            .iter()
            .filter_map(|p| agora_platform::process_cpu_usec(*p).ok())
            .sum::<u64>()
            / 1000;
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", &job])
            .status();
        let without = read(10_000);
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", &unit])
            .status();
        let _ = agent.wait();
        assert_eq!(lines, ["dead\n", "job\n"]);
        let usage = usage.expect("the agent's scope");
        assert_eq!(usage.unit, unit);
        let scope_ms = usage.cpu_usec / 1000;
        assert_eq!(usage.pids, [root], "only the sleeping one lives there");
        assert_eq!(with.processes, 2, "it and the job: {with:?}");
        assert!(with.memory_bytes > usage.memory_bytes, "{with:?} {usage:?}");
        let counted = scope_ms + job_ms;
        assert!(job_ms > 50, "the job was busy: {job_ms} ms");
        assert!(
            with.cpu_ms.abs_diff(counted) <= 50,
            "{with:?}: the scope {scope_ms} ms and the job {job_ms} ms, the dead one not a second time"
        );
        assert_eq!(
            (late.pids.len(), late.pids.contains(&root)),
            (1, false),
            "the job alone: {late:?}, the agent {root}"
        );
        assert_eq!(without.processes, 1, "{without:?}");
        assert!(without.cpu_ms >= with.cpu_ms, "{without:?} after {with:?}");
    }

    /// ADR-0197: the name says which node started the scope for which agent, and nothing else is such a name.
    #[test]
    fn a_scopes_name_says_its_agent_and_the_node_that_named_it() {
        let of = |unit| scope_namer(unit, "agent-7");
        assert_eq!(
            of("agora-agent-7-1797000000000000000-4242-3.scope"),
            Some(4242)
        );
        assert_eq!(of("agora-agent-71-1797000000000000000-4242-3.scope"), None);
        assert_eq!(of("agora-agent-7-x-4242-3.scope"), None);
        assert_eq!(of("agora-agent-7-1797-4242.scope"), None);
        assert_eq!(of("agora-agent-7-1797-4242-3"), None);
    }

    /// t-19502, on a real user manager: an agent the keeper held through the end of its node is still read from its own scope, named by
    /// that node, with what left its tree; an agent of the same id that a node inside that scope runs is not.
    #[test]
    fn a_kept_agents_scope_is_its_own_and_not_that_of_an_agent_within() {
        let manager = std::env::consts::OS == "linux"
            && std::process::Command::new("systemctl")
                .args(["--user", "is-system-running"])
                .output()
                .is_ok_and(|o| !o.stdout.is_empty());
        if !manager {
            return;
        }
        let me = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        // No process has this id: the node that named the scope is gone.
        let unit = format!("agora-agent-1-{nanos}-4194999-1.scope");
        // Beside itself: one that left its tree, and one below it that stands for a node within, with an agent of its own.
        let script = "(sleep 60 >/dev/null 2>&1 &) ; sh -c 'sleep 60 >/dev/null 2>&1 & echo $!; wait' & wait";
        let mut agent = std::process::Command::new("systemd-run")
            .args(["--user", "--scope", "--quiet", "--collect"])
            .arg(format!("--unit={unit}"))
            .args(["sh", "-c", script])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn");
        let root = agent.id();
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(agent.stdout.take().expect("stdout")),
            &mut line,
        )
        .expect("read");
        // The agent within, then the shell that started it.
        let within: Vec<u32> = agora_platform::process_tree(root)
            .expect("tree")
            .iter()
            .filter(|p| line.trim().parse() == Ok(p.pid))
            .flat_map(|p| [p.pid, p.ppid])
            .collect();
        let read = |root: u32| {
            let roots = [(AgentId::new("agent-1"), root)];
            let (mut memos, mut sampler) =
                (HashMap::new(), crate::agent_resources::Sampler::default());
            agent_readings(&roots, &mut memos, &mut sampler, 0);
            agent_readings(&roots, &mut memos, &mut sampler, 10_000)[0].1
        };
        let (kept, inner) = (read(root), within.first().map(|p| read(*p)));
        let asked = [
            own_scope(&unit, "agent-1", root, me),
            own_scope(&unit, "agent-2", root, me),
            // The node stands in the scope itself.
            within
                .get(1)
                .is_some_and(|node| own_scope(&unit, "agent-1", root, *node)),
            // What started the agent does, and the node was started again elsewhere since.
            within
                .first()
                .is_some_and(|p| own_scope(&unit, "agent-1", *p, me)),
        ];
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", &unit])
            .status();
        let _ = agent.wait();
        assert_eq!(within.len(), 2, "{line:?}");
        assert_eq!(asked, [true, false, false, false]);
        assert_eq!((kept.processes, kept.outliving), (4, 1), "{kept:?}");
        assert_eq!(inner.map(|r| (r.processes, r.outliving)), Some((1, 0)));
    }

    #[test]
    fn memory_is_reported_again_only_when_it_moved_a_lot() {
        assert!(!memory_moved(0, 0));
        assert!(
            memory_moved(0, 1 << 20),
            "the first measurement after nothing"
        );
        let gib = 1u64 << 30;
        assert!(!memory_moved(gib, gib + (gib / 5)), "20% up");
        assert!(memory_moved(gib, gib + (gib / 3)), "33% up");
        assert!(memory_moved(gib, gib / 2), "half down");
        let big = 8 * gib;
        assert!(memory_moved(big, big + (300 << 20)), "300 MiB on 8 GiB");
        assert!(!memory_moved(big, big + (200 << 20)), "200 MiB on 8 GiB");
    }

    #[test]
    fn an_agents_memory_counts_its_whole_process_tree() {
        // A shell with a child below it, as an agent with the tools it started. On Windows a native one: Git for Windows' `sh`
        // starts `sleep` through a helper that exits, so `sleep`'s parent is gone and no tree leads to it.
        let mut shell = if std::env::consts::OS == "windows" {
            std::process::Command::new("cmd")
                .args(["/c", "ping -n 30 127.0.0.1 >nul"])
                .spawn()
        } else {
            std::process::Command::new("sh")
                .args(["-c", "sleep 30 & wait"])
                .spawn()
        }
        .expect("spawn");
        let pid = shell.id();
        // The child shows up once the shell has started it, which takes a while on a busy machine (windows' fix).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let tree = loop {
            let tree = agora_platform::process_tree(pid).expect("tree");
            if tree.len() >= 2 || std::time::Instant::now() > deadline {
                break tree;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let measured = agents_memory(&[pid]);
        // Counted once, however often it is named. Measured again after it, since the child may still be growing (its `exec` of
        // `sleep` lands between two samples on a busy machine: CI run 46261157676 saw 10 MB against 5 MB with no double count).
        let again = agents_memory(&[pid, pid]);
        let after = agents_memory(&[pid]).max(measured);
        let own = agora_platform::process_stats(pid)
            .map(|s| s.rss_bytes)
            .expect("stats");
        let _ = shell.kill();
        let _ = shell.wait();
        assert!(tree.len() >= 2, "the shell and its child: {tree:?}");
        assert!(
            measured > own,
            "the child is counted too: {measured} vs {own}"
        );
        assert!(
            again < after + after / 2,
            "{again} vs {measured} and {after}"
        );
        assert_eq!(
            agents_memory(&[u32::MAX - 1]),
            0,
            "a process that does not exist"
        );
    }

    /// ADR-0197 (t-11275): one reading of an agent counts its whole tree (its processes, their memory and CPU time) outside a scope of
    /// its own; an agent whose process is gone is left out. t-11929: its child is read for the sampler by its program name, never the
    /// agent's own process.
    #[test]
    fn an_agents_reading_counts_its_tree_and_leaves_out_a_gone_one() {
        let mut shell = if std::env::consts::OS == "windows" {
            std::process::Command::new("cmd")
                .args(["/c", "ping -n 30 127.0.0.1 >nul"])
                .spawn()
        } else {
            std::process::Command::new("sh")
                .args(["-c", "sleep 30 & wait"])
                .spawn()
        }
        .expect("spawn");
        let pid = shell.id();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while agora_platform::process_tree(pid).map_or(0, |t| t.len()) < 2
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let agent = AgentId::new("agent-1");
        let gone = AgentId::new("agent-2");
        let readings = agent_readings(
            &[(agent.clone(), pid), (gone, u32::MAX - 1)],
            &mut HashMap::new(),
            &mut crate::agent_resources::Sampler::default(),
            0,
        );
        let _ = shell.kill();
        let _ = shell.wait();
        assert_eq!(readings.len(), 1, "{readings:?}");
        let (id, r, kids) = &readings[0];
        assert!(
            kids.iter().all(|k| k.pid != pid)
                && kids.iter().any(|k| {
                    let n = k.name.to_lowercase();
                    n.starts_with("sleep") || n.starts_with("ping")
                }),
            "its child by name, not the agent's own process: {kids:?}"
        );
        assert_eq!(id, &agent);
        assert!(r.processes >= 2, "the shell and its child: {r:?}");
        assert!(r.memory_bytes > 0, "{r:?}");
        // Even when the test runs in an agent's scope (an agent's own run): that scope is not agent-1's of this node.
        assert_eq!(
            r.outliving, 0,
            "no scope of its own: nothing outlives a tree it cannot see"
        );
    }

    /// ADR-0197 build note (t-11529): on Windows an agent started in a terminal of Agora's own is read from its job, by the job's name
    /// (the memo of an agent read from its own aggregate is kept; one read from the process table has none).
    #[test]
    fn a_windows_agent_is_read_from_its_job() {
        if std::env::consts::OS != "windows" {
            return;
        }
        let mut pty = agora_platform::spawn(&agora_platform::PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            "ping -n 30 127.0.0.1 >nul".into(),
        ]))
        .expect("spawn");
        let pid = pty.pid();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while agora_platform::agent_job_reading(pid).map_or(0, |j| j.pids.len()) < 2
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let agent = AgentId::new("agent-1");
        let mut memos = HashMap::new();
        let readings = agent_readings(
            &[(agent.clone(), pid)],
            &mut memos,
            &mut crate::agent_resources::Sampler::default(),
            0,
        );
        let _ = pty.kill();
        let _ = pty.wait();
        assert_eq!(readings.len(), 1, "{readings:?}");
        let (_, r, _) = &readings[0];
        assert!(r.processes >= 2, "cmd and ping: {r:?}");
        assert!(r.memory_bytes > 0, "{r:?}");
        assert_eq!(
            r.memory_peak_bytes, 0,
            "a job's peak is left to the sampler: {r:?}"
        );
        assert!(
            memos.contains_key(&agent),
            "read from the job, not the process table"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(super) mod announce_tests {
    use super::*;

    /// A test's sink and its folder, removed (after the sink) when the test ends: before, every run left its agora-announce-*
    /// folders in the temp folder.
    struct Scratch {
        sink: Option<EventSink>,
        dir: std::path::PathBuf,
    }

    impl std::ops::Deref for Scratch {
        type Target = EventSink;
        fn deref(&self) -> &EventSink {
            self.sink.as_ref().unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            self.sink.take();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn sink(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("agora-announce-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Scratch {
            sink: Some(EventSink::open(&dir, "n1").unwrap()),
            dir,
        }
    }

    /// t-11594: towards a hub that did not agree to keep browsers, an unchanged one is said again as always; one that did hears it once,
    /// and once more after an agent started, which clears what the hub kept, or after a link that did not agree.
    #[test]
    fn browsers_are_renewed_only_towards_a_hub_that_does_not_keep_them() {
        use crate::browser_notice::Renew;
        let s = sink("browsers-kept");
        let started = |id: &str| {
            Body::AgentStarted(v1::AgentStarted {
                agent_id: id.into(),
                ..Default::default()
            })
        };
        assert_eq!(s.browsers_renew(), Renew::Late, "no link yet");
        s.set_browsers_kept_link(false);
        s.record(started("1"));
        assert_eq!(s.browsers_renew(), Renew::Late, "it does not say the word");
        s.set_browsers_kept_link(true);
        assert_eq!(s.browsers_renew(), Renew::Now);
        assert_eq!(s.browsers_renew(), Renew::Never);
        // The same hub again.
        s.set_browsers_kept_link(true);
        assert_eq!(s.browsers_renew(), Renew::Never);
        s.record(started("2"));
        assert_eq!(s.browsers_renew(), Renew::Now);
        assert_eq!(s.browsers_renew(), Renew::Never);
        // A hub without the word, then one with it: what the first heard does not count for the second.
        s.set_browsers_kept_link(false);
        assert_eq!(s.browsers_renew(), Renew::Late);
        s.set_browsers_kept_link(true);
        assert_eq!(s.browsers_renew(), Renew::Now);
    }

    /// ADR-0171 (t-5890 step 2b): a clone's progress lines are kept for the hub link only while it agreed on `git.clone.v1`, at most
    /// `CLONE_LINES`, and a link that did not agree drops what was kept.
    #[test]
    fn clone_lines_are_kept_only_for_a_link_that_agreed() {
        let s = sink("clone-lines");
        let line = |seq| v1::RepoCloneProgress {
            clone_id: "cl-1-0".into(),
            seq,
            ..Default::default()
        };
        s.push_clone_line(line(1));
        assert!(s.take_clone_lines().is_empty(), "no link agreed yet");
        s.set_clone_link(true);
        for seq in 1..=(super::super::CLONE_LINES as u64 + 5) {
            s.push_clone_line(line(seq));
        }
        let kept = s.take_clone_lines();
        assert_eq!(kept.len(), super::super::CLONE_LINES);
        assert_eq!(
            (kept[0].seq, kept[kept.len() - 1].seq),
            (1, super::super::CLONE_LINES as u64)
        );
        assert!(s.take_clone_lines().is_empty());
        s.push_clone_line(line(99));
        s.set_clone_link(false);
        assert!(
            s.take_clone_lines().is_empty(),
            "dropped with a link that did not agree"
        );
    }

    /// ADR-0122: an agent that exits to be restarted keeps its shared servers' file and skills (the restart's arguments name them);
    /// one that ends, gives up or is stopped loses them.
    #[test]
    fn an_agent_restarted_after_a_crash_keeps_what_it_was_given() {
        let s = sink("shared-restart");
        let dir = std::env::temp_dir().join(format!("agora-shared-restart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shared = Arc::new(crate::shared_items::SharedItems::open_with(
            &dir,
            "n1",
            Box::new(|_, _, _, _| false),
            crate::shared_items::SharePolicy::default(),
        ));
        s.set_shared(Arc::clone(&shared));
        let skills = shared.skills_dir("a");
        std::fs::create_dir_all(&skills).unwrap();
        let exited = SupervisorEvent::Exited {
            agent: AgentId::new("a"),
            status: agora_platform::ExitStatus {
                code: Some(1),
                signal: None,
            },
        };
        let restarting = SupervisorEvent::Restarting {
            agent: AgentId::new("a"),
            attempt: 1,
            after: std::time::Duration::from_secs(1),
        };
        s.supervisor_events(&[exited.clone(), restarting], &[]);
        assert!(skills.exists(), "kept for the restart");
        s.supervisor_events(&[exited], &[]);
        assert!(!skills.exists(), "gone when it ends");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0122 decision 7: a run the holder kept through a node restart is said up again with the shared items its start said (the
    /// ledger kept them), although it is taken up before this node's shared items are open; once they are, they take the list back,
    /// so a later announcement says it too. The skills its start said it was not given (Amendment B decision 7) are said again the
    /// same way, after the given ones and with their reason. A new start says only what its own launch was given.
    #[test]
    fn a_taken_up_run_says_the_shared_items_it_was_started_with() {
        let s = sink("shared-takeup");
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        let item = |name: &str, hash: &str| v1::SharedItemRef {
            name: name.into(),
            item_hash: hash.into(),
            not_given_code: String::new(),
        };
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "held".into(),
                kind: "probe".into(),
                worktree_id: "/wt/held".into(),
                shared_items: vec![
                    item("docs", "h1"),
                    item("bad name", "h2"),
                    v1::SharedItemRef {
                        not_given_code: "kind_takes_no_skills".into(),
                        ..item("review", "h4")
                    },
                    item("lint", "h3"),
                ],
                ..Default::default()
            }),
            1,
        );
        s.set_ledger(Arc::clone(&ledger));
        let given = |b: &Body, id: &str| match b {
            Body::AgentStarted(a) if a.agent_id == id => Some(
                a.shared_items
                    .iter()
                    .filter(|i| i.not_given_code.is_empty())
                    .map(|i| (i.name.clone(), i.item_hash.clone()))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        // Everything the start is said with, in order: the given items, then the one it was not given, with its reason.
        let started_with = |b: &Body, id: &str| match b {
            Body::AgentStarted(a) if a.agent_id == id => Some(
                a.shared_items
                    .iter()
                    .map(|i| (i.name.clone(), i.not_given_code.clone()))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let said_with = vec![
            ("docs".to_string(), String::new()),
            ("lint".to_string(), String::new()),
            ("review".to_string(), "kind_takes_no_skills".to_string()),
        ];
        let kept = vec![
            ("docs".to_string(), "h1".to_string()),
            ("lint".to_string(), "h3".to_string()),
        ];
        let mark = s.next_seq() - 1;
        s.agent_taken_up(&view("held", true, true), None);
        let said_now = said(&s, mark);
        assert_eq!(
            said_now.iter().find_map(|b| given(b, "held")),
            Some(kept.clone())
        );
        assert_eq!(
            said_now.iter().find_map(|b| started_with(b, "held")),
            Some(said_with.clone()),
            "the skill it was not given is said again as not given"
        );
        assert_eq!(
            ledger.get("held").unwrap().shared_items,
            kept,
            "the re-statement keeps it"
        );
        assert_eq!(
            ledger.get("held").unwrap().shared_not_given.len(),
            1,
            "and what it was not given"
        );

        let dir = std::env::temp_dir().join(format!("agora-shared-takeup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shared = Arc::new(crate::shared_items::SharedItems::open_with(
            &dir,
            "n1",
            Box::new(|_, _, _, _| false),
            crate::shared_items::SharePolicy::default(),
        ));
        shared.restore_given(
            "held",
            shared_refs(&ledger.get("held").unwrap().shared_items),
        );
        shared.restore_given("held", vec![item("other", "h9")]);
        shared.restore_not_given(
            "held",
            not_given_refs(&ledger.get("held").unwrap().shared_not_given),
        );
        shared.restore_not_given(
            "held",
            vec![v1::SharedItemRef {
                not_given_code: "skills_not_loaded".into(),
                ..item("other", "h9")
            }],
        );
        s.set_shared(Arc::clone(&shared));
        let mark = s.next_seq() - 1;
        s.announce_present(&[view("held", true, true)], &[], Announce::Present);
        let said_later = said(&s, mark);
        assert_eq!(said_later.iter().find_map(|b| given(b, "held")), Some(kept));
        assert_eq!(
            said_later.iter().find_map(|b| started_with(b, "held")),
            Some(said_with)
        );

        // A new start of an agent the ledger knows (a restart after a crash) says what its own launch was given: nothing here.
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "fresh".into(),
                kind: "probe".into(),
                worktree_id: "/wt/fresh".into(),
                shared_items: vec![item("docs", "h1")],
                ..Default::default()
            }),
            2,
        );
        let mark = s.next_seq() - 1;
        launched(&s, "fresh", true);
        assert_eq!(
            said(&s, mark).iter().find_map(|b| given(b, "fresh")),
            Some(Vec::new())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0155 (supplement, field 40): a fresh agent's first `AgentStarted` says its first run; a restart with a new run repeats it
    /// unchanged, and so does a re-statement. A process taken up without a ledger entry has no proven first run, and a start the
    /// ledger cannot see (no ledger) says none either.
    #[test]
    fn agent_started_says_the_first_run_the_ledger_kept() {
        let s = sink("first-run");
        let first = |b: &Body, id: &str| match b {
            Body::AgentStarted(a) if a.agent_id == id => {
                Some((a.run_id.clone(), a.first_run_id.clone()))
            }
            _ => None,
        };
        let start = |s: &EventSink, id: &str, run: u8| {
            let mark = s.next_seq() - 1;
            s.agent_started_with(
                &AgentId::new(id),
                "p",
                "n1",
                "/wt/a",
                "probe",
                "",
                &crate::launch_options::LaunchChoice::default(),
                Some([run; 16]),
                None,
            );
            said(s, mark).iter().find_map(|b| first(b, id)).unwrap()
        };
        assert_eq!(
            start(&s, "agent-1", 1),
            (vec![1; 16], Vec::new()),
            "no ledger: none"
        );
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        s.set_ledger(Arc::clone(&ledger));
        assert_eq!(start(&s, "agent-2", 2), (vec![2; 16], vec![2; 16]));
        assert_eq!(
            start(&s, "agent-2", 3),
            (vec![3; 16], vec![2; 16]),
            "a restart keeps it"
        );
        let mut up = view("agent-2", true, false);
        up.run_id = Some([3; 16]);
        let mark = s.next_seq() - 1;
        s.announce_present(&[up], &[], Announce::Present);
        assert_eq!(
            said(&s, mark).iter().find_map(|b| first(b, "agent-2")),
            Some((vec![3; 16], vec![2; 16])),
            "a re-statement keeps it"
        );
        let mut held = view("held", true, false);
        held.run_id = Some([4; 16]);
        let mark = s.next_seq() - 1;
        s.agent_taken_up(&held, None);
        assert_eq!(
            said(&s, mark).iter().find_map(|b| first(b, "held")),
            Some((vec![4; 16], Vec::new())),
            "a take-up without an entry proves no first run"
        );
    }

    pub(in crate::daemon) fn view(id: &str, running: bool, terminal: bool) -> AgentView {
        AgentView {
            resumable_kind: false,
            launch_settings: Vec::new(),
            directory: false,
            terminal: terminal && running,
            level: agora_core::IntegrationLevel::L1Manifest,
            id: AgentId::new(id),
            kind: "probe".into(),
            state: AgentState::Idle,
            reported: false,
            worktree: PathBuf::from(format!("/wt/{id}")),
            branch: format!("agent/{id}"),
            project: "p".into(),
            running,
            wake_started: false,
            restarts: 0,
            run_id: None,
            parent: None,
            launch_options: Vec::new(),
            skips_permissions: false,
            resume_permission_reason: None,
            runs_inside: None,
            account: None,
            confinement: None,
            confinement_next: "off",
            held: false,
            held_confined: None,
            kept_job: None,
            unconfined_kept_job: None,
            picked: false,
            fork: None,
            moved: None,
            mesh_tools: true,
            host_restarted: false,
            blank: false,
        }
    }

    /// ADR-0039 Amendment D: every `NodeOnline` of one process carries the same run ID, 32 lowercase hexadecimal characters; another
    /// process (another sink) has its own.
    #[test]
    fn node_online_carries_one_run_id_per_process() {
        let dir = std::env::temp_dir().join(format!("agora-online-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir, "n1").unwrap();
        let ids = |s: &EventSink, mark: u64| -> Vec<String> {
            said(s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::NodeOnline(o) => Some(o.process_run_id),
                    _ => None,
                })
                .collect()
        };
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        s.node_online("n1");
        let said_ids = ids(&s, mark);
        assert_eq!(said_ids.len(), 2);
        let id = &said_ids[0];
        assert_eq!(id.len(), 32);
        assert!(
            id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{id}"
        );
        assert_eq!(&said_ids[1], id, "the same process says the same run");
        assert_eq!(s.process_run_id(), id);
        drop(s);
        let again = EventSink::open(&dir, "n1").unwrap();
        assert_ne!(again.process_run_id(), id, "a new process has a new run");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0157 Amendment A: `NodeOnline` says the project folders the node could not open, as given and in order, within the caps
    /// (the first 64; an empty or over-long one dropped); none before they are set, and each start says them again.
    #[test]
    fn node_online_says_the_project_folders_it_could_not_open() {
        let dir = std::env::temp_dir().join(format!("agora-online-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir, "n1").unwrap();
        let online = |s: &EventSink, mark: u64| {
            said(s, mark)
                .into_iter()
                .find_map(|b| match b {
                    Body::NodeOnline(o) => Some(o.missing_projects),
                    _ => None,
                })
                .unwrap()
        };
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert!(online(&s, mark).is_empty(), "none before they are set");

        let long = format!("/{}", "a".repeat(agora_protocol::MAX_MISSING_PROJECT_BYTES));
        let mut folders = vec![
            std::path::PathBuf::from("/home/eda/gone"),
            std::path::PathBuf::from(&long),
            std::path::PathBuf::from("/home/eda/no-commit"),
        ];
        folders.extend((0..70).map(|i| std::path::PathBuf::from(format!("/p/{i}"))));
        s.set_missing_projects(&folders);
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        let said = online(&s, mark);
        assert_eq!(said[..2], ["/home/eda/gone", "/home/eda/no-commit"]);
        assert!(
            said.iter().all(|f| f != &long),
            "an over-long folder is dropped"
        );
        // The first 64 given, less the one dropped; the rest past 64 never.
        assert_eq!(said.len(), agora_protocol::MAX_MISSING_PROJECTS - 1);
        assert_eq!(said.last().map(String::as_str), Some("/p/60"));
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), said, "each start says them again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-10728, ADR-0083 Amendment B: each `NodeOnline` says what confinement really closes on this machine. (Nothing on Windows while its
    /// confinement is off, so there this only holds that nothing is claimed.)
    #[test]
    fn node_online_says_what_confinement_closes_here() {
        let dir = std::env::temp_dir().join(format!("agora-online-closes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir, "n1").unwrap();
        let (sockets, offline) = crate::machine_confinement::now();
        assert_eq!(!offline.is_empty(), agora_platform::sandbox_supported());
        for _ in 0..2 {
            let mark = s.next_seq() - 1;
            s.node_online("n1");
            let words = said(&s, mark).into_iter().find_map(|b| match b {
                Body::NodeOnline(o) => Some((o.confinement_sockets, o.confinement_offline)),
                _ => None,
            });
            assert_eq!(words, Some((sockets.to_string(), offline.to_string())));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0151 Amendment A (t-6046): `NodeOnline` says the root step the update's note leaves, read again each time it is said: while
    /// the node does not run that build; once it does, never again, and the note is gone.
    #[test]
    fn node_online_says_the_root_step_left_until_it_runs_that_build() {
        let dir =
            std::env::temp_dir().join(format!("agora-online-root-step-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("data"), "n1").unwrap();
        let online = |s: &EventSink, mark: u64| {
            said(s, mark)
                .into_iter()
                .find_map(|b| match b {
                    Body::NodeOnline(o) => Some((o.root_step_build, o.root_step_command)),
                    _ => None,
                })
                .unwrap()
        };
        let none = (String::new(), String::new());
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), none, "none before a source is set");

        let home = dir.join("home");
        let to = "/usr/libexec/agora-step/agora";
        let command =
            format!("sudo install -o root -g root -m 0755 /home/eda/.local/bin/agora {to}");
        s.set_root_step(crate::root_step::Source {
            note: crate::root_step::note_path(&home),
            named: Some(std::path::PathBuf::from(to)),
        });
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), none, "no note, no step");

        crate::root_step::write(&home, "999.0.0", &command).unwrap();
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), ("999.0.0".to_string(), command.clone()));

        // The update after the install: the note names the build this node runs, so the step was taken.
        crate::root_step::write(&home, env!("CARGO_PKG_VERSION"), &command).unwrap();
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), none);
        assert!(!crate::root_step::note_path(&home).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment A (t-645): `NodeOnline` names the release target this build runs and, once the node takes updates from its
    /// hub, the channel it follows; before that, no channel.
    #[test]
    fn node_online_names_the_release_target_and_the_update_channel() {
        let dir = std::env::temp_dir().join(format!("agora-online-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir, "n1").unwrap();
        let online = |s: &EventSink, mark: u64| {
            said(s, mark)
                .into_iter()
                .find_map(|b| match b {
                    Body::NodeOnline(o) => Some((o.release_target, o.update_channel)),
                    _ => None,
                })
                .unwrap()
        };
        let target = agora_protocol::release::this_target()
            .map(|(t, _)| t.to_string())
            .unwrap_or_default();
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), (target.clone(), String::new()));
        s.set_update_channel("preview");
        let mark = s.next_seq() - 1;
        s.node_online("n1");
        assert_eq!(online(&s, mark), (target, "preview".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn said(s: &EventSink, mark: u64) -> Vec<Body> {
        s.events_after(mark)
            .into_iter()
            .filter_map(|e| e.body)
            .collect()
    }

    /// t-17968: a branch switched in a selected folder registers it again, every other field (its count included) as it was; the same
    /// branch, a folder this node did not register and a second look say nothing; the session ledger and a later announcement keep the
    /// new branch, for each agent in the folder.
    #[test]
    fn a_switched_branch_registers_the_folder_again_and_is_kept() {
        let s = sink("follow-branch");
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        s.set_ledger(Arc::clone(&ledger));
        let registered = v1::WorkspaceRegistered {
            workspace_id: "directory:/w/p1".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/p1".into(),
            git_root: "/w/p1".into(),
            branch: "main".into(),
            managed_worktree: false,
            files_changed: 0,
        };
        s.record(Body::WorkspaceRegistered(registered.clone()));
        for a in ["a1", "a2"] {
            s.record(Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: a.into(),
                workspace_id: "directory:/w/p1".into(),
            }));
            s.record(Body::AgentStarted(v1::AgentStarted {
                agent_id: a.into(),
                node_id: "n1".into(),
                project_id: "p1".into(),
                kind: "fake".into(),
                level: 2,
                ..Default::default()
            }));
        }
        s.record(Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
            workspace_id: "directory:/w/p1".into(),
            files_changed: 3,
            ..Default::default()
        }));
        let folder = std::path::Path::new("/w/p1");
        let mark = s.next_seq() - 1;
        assert!(!s.follow_branch(folder, "main"), "the same branch");
        assert!(
            !s.follow_branch(std::path::Path::new("/w/other"), "x"),
            "not registered here"
        );
        assert!(said(&s, mark).is_empty());
        assert!(s.follow_branch(folder, "feature"));
        assert_eq!(
            said(&s, mark),
            vec![Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                branch: "feature".into(),
                files_changed: 3,
                ..registered.clone()
            })]
        );
        let mark = s.next_seq() - 1;
        assert!(!s.follow_branch(folder, "feature"), "seen again");
        assert!(said(&s, mark).is_empty());
        for a in ["a1", "a2"] {
            assert_eq!(
                ledger.get(a).unwrap().branch,
                "feature",
                "{a} resumes on it"
            );
        }
        // A detached HEAD has no branch.
        assert!(s.follow_branch(folder, ""));
        assert_eq!(ledger.get("a1").unwrap().branch, "");
        assert!(s.follow_branch(folder, "feature"));
        // The hub away and back: the announcement says the branch of now.
        let mark = s.next_seq() - 1;
        s.announce_present(&[], &[], super::super::Announce::Present);
        let branches: Vec<String> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::WorkspaceRegistered(w) if w.workspace_id == "directory:/w/p1" => {
                    Some(w.branch)
                }
                _ => None,
            })
            .collect();
        assert_eq!(branches, vec!["feature".to_string()]);
    }

    /// t-17968 (agent-335): a branch repair says the folder's count again. t-17991: an announcement restated from a copy taken before
    /// the repair no longer puts the old branch back, so the next read finds nothing to repair.
    #[test]
    fn a_branch_repair_says_the_count_again_after_a_stale_announcement() {
        use super::super::workers::{follow_branch, Said};
        let s = sink("branch-stale-copy");
        let old = v1::WorkspaceRegistered {
            workspace_id: "directory:/w/p2".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/p2".into(),
            branch: "main".into(),
            ..Default::default()
        };
        s.record(Body::WorkspaceRegistered(old.clone()));
        let folder = std::path::Path::new("/w/p2");
        let mut last = Said::new();
        let counted = (2, 0, 0, String::new());
        last.insert((folder.to_path_buf(), true), counted.clone());
        last.insert(
            (std::path::PathBuf::from("/w/other"), true),
            counted.clone(),
        );
        assert!(!follow_branch(&s, &mut last, folder, "main"));
        assert_eq!(last.len(), 2, "nothing registered, nothing said again");
        assert!(follow_branch(&s, &mut last, folder, "feature"));
        assert!(
            !last.contains_key(&(folder.to_path_buf(), true)),
            "the count is said again"
        );
        assert!(
            last.contains_key(&(std::path::PathBuf::from("/w/other"), true)),
            "only this folder's"
        );
        last.insert((folder.to_path_buf(), true), counted.clone());
        // The announcement's copy was taken before the repair: what it restates is the branch known now.
        let mark = s.next_seq() - 1;
        s.restate(Body::WorkspaceRegistered(old));
        assert!(matches!(
            said(&s, mark).as_slice(),
            [Body::WorkspaceRegistered(w)] if w.branch == "feature"
        ));
        assert!(
            !follow_branch(&s, &mut last, folder, "feature"),
            "nothing to repair"
        );
        assert!(
            last.contains_key(&(folder.to_path_buf(), true)),
            "nor a count to say again"
        );
    }

    /// t-17991 (agent-335): a branch repair is decided under the log's lock, of the registration known then: one for a folder removed
    /// after the watcher's first look records nothing, so the removed folder never comes back; the session ledger learns only a repair
    /// that was written.
    #[test]
    fn a_branch_repair_never_brings_back_a_removed_folder() {
        let s = sink("branch-removed");
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        s.set_ledger(Arc::clone(&ledger));
        s.record(Body::WorkspaceRegistered(v1::WorkspaceRegistered {
            workspace_id: "directory:/w/p4".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/p4".into(),
            branch: "main".into(),
            ..Default::default()
        }));
        s.record(Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
            agent_id: "a4".into(),
            workspace_id: "directory:/w/p4".into(),
        }));
        s.record(Body::AgentStarted(v1::AgentStarted {
            agent_id: "a4".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            kind: "fake".into(),
            level: 2,
            ..Default::default()
        }));
        assert!(!s.record_branch("directory:/w/p4", "main"), "already on it");
        assert!(s.record_branch("directory:/w/p4", "feature"));
        assert_eq!(
            ledger.get("a4").unwrap().branch,
            "feature",
            "learned once written"
        );
        // Removed between the watcher's first look and its record.
        s.record(Body::WorktreeRemoved(v1::WorktreeRemoved {
            worktree_id: "/w/p4".into(),
        }));
        let mark = s.next_seq() - 1;
        assert!(!s.record_branch("directory:/w/p4", "other"));
        assert!(said(&s, mark).is_empty(), "nothing recorded");
        assert_eq!(ledger.get("a4").unwrap().branch, "feature", "nor learned");
        let mark = s.next_seq() - 1;
        s.announce_present(&[], &[], super::super::Announce::Present);
        assert!(
            !said(&s, mark).iter().any(
                |b| matches!(b, Body::WorkspaceRegistered(w) if w.workspace_id == "directory:/w/p4")
            ),
            "the removed folder is not announced"
        );
    }

    /// t-17991: an announcement copies the folders' registrations and restates them afterwards. What the Git watcher records in between
    /// (a count, a branch) is what the restatement says and what a later announcement says too: the older copy never comes back. A
    /// folder removed in between is not said again, and a calm folder is said as it is, once per announcement.
    #[test]
    fn an_announcement_never_puts_a_folders_older_count_or_branch_back() {
        let s = sink("announce-stale-copy");
        let old = v1::WorkspaceRegistered {
            workspace_id: "directory:/w/p3".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/p3".into(),
            branch: "main".into(),
            ..Default::default()
        };
        s.record(Body::WorkspaceRegistered(old.clone()));
        let folder_of = |b: &Body| match b {
            Body::WorkspaceRegistered(w) if w.workspace_id == "directory:/w/p3" => {
                Some((w.branch.clone(), w.files_changed))
            }
            _ => None,
        };
        let announced = |s: &EventSink| {
            let mark = s.next_seq() - 1;
            s.announce_present(&[], &[], super::super::Announce::Present);
            said(s, mark)
                .iter()
                .filter_map(folder_of)
                .collect::<Vec<_>>()
        };
        // The count: recorded after the announcement's copy, before its restatement.
        s.record(Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
            workspace_id: "directory:/w/p3".into(),
            files_changed: 3,
            ..Default::default()
        }));
        let mark = s.next_seq() - 1;
        s.restate(Body::WorkspaceRegistered(old.clone()));
        assert_eq!(
            said(&s, mark)
                .iter()
                .filter_map(folder_of)
                .collect::<Vec<_>>(),
            vec![("main".to_string(), 3)],
            "the count known now, not the copy's"
        );
        assert_eq!(
            announced(&s),
            vec![("main".to_string(), 3)],
            "and kept for the next one"
        );
        // The branch, the same way.
        assert!(s.follow_branch(std::path::Path::new("/w/p3"), "feature"));
        let mark = s.next_seq() - 1;
        s.restate(Body::WorkspaceRegistered(old.clone()));
        assert_eq!(
            said(&s, mark)
                .iter()
                .filter_map(folder_of)
                .collect::<Vec<_>>(),
            vec![("feature".to_string(), 3)]
        );
        assert!(
            !s.follow_branch(std::path::Path::new("/w/p3"), "feature"),
            "nothing to repair"
        );
        // A calm folder: each announcement says it once, as it is.
        assert_eq!(announced(&s), vec![("feature".to_string(), 3)]);
        assert_eq!(announced(&s), vec![("feature".to_string(), 3)]);
        // Removed after the copy: not said again.
        s.record(Body::WorktreeRemoved(v1::WorktreeRemoved {
            worktree_id: "/w/p3".into(),
        }));
        let mark = s.next_seq() - 1;
        s.restate(Body::WorkspaceRegistered(old));
        assert!(said(&s, mark).iter().filter_map(folder_of).next().is_none());
        assert!(announced(&s).is_empty());
    }

    /// t-18240 (t-17991 follow-up): an announcement never restates `AgentWorkspaceBound` for a folder removed after the
    /// announcement took its copy, nor puts that binding back into `reported.bound`; a binding for a folder still registered is
    /// still restated.
    #[test]
    fn an_announcement_never_binds_an_agent_to_a_removed_folder() {
        let s = sink("announce-bound-removed");
        let gone = v1::WorkspaceRegistered {
            workspace_id: "directory:/w/gone".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/gone".into(),
            branch: "main".into(),
            ..Default::default()
        };
        let live = v1::WorkspaceRegistered {
            workspace_id: "directory:/w/live".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            path: "/w/live".into(),
            branch: "main".into(),
            ..Default::default()
        };
        s.record(Body::WorkspaceRegistered(gone));
        s.record(Body::WorkspaceRegistered(live));
        let gone_bind = v1::AgentWorkspaceBound {
            agent_id: "a-gone".into(),
            workspace_id: "directory:/w/gone".into(),
        };
        let live_bind = v1::AgentWorkspaceBound {
            agent_id: "a-live".into(),
            workspace_id: "directory:/w/live".into(),
        };
        s.record(Body::AgentWorkspaceBound(gone_bind.clone()));
        s.record(Body::AgentWorkspaceBound(live_bind.clone()));
        // Removed after the announcement took its copy of `reported`.
        s.record(Body::WorktreeRemoved(v1::WorktreeRemoved {
            worktree_id: "/w/gone".into(),
        }));
        let mark = s.next_seq() - 1;
        s.restate(Body::AgentWorkspaceBound(gone_bind));
        assert!(
            said(&s, mark).is_empty(),
            "a removed folder must not be bound again"
        );
        assert!(
            !s.reported
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .bound
                .contains_key("a-gone"),
            "reported.bound must not keep a binding to a removed folder"
        );
        s.restate(Body::AgentWorkspaceBound(live_bind.clone()));
        assert_eq!(
            said(&s, mark),
            vec![Body::AgentWorkspaceBound(live_bind)],
            "a still-registered folder's binding is still restated"
        );
    }

    /// ADR-0190 Amendment E: the count says `wake_turn` only while the run says that its last notice began a turn and that notice covered
    /// the newest direct item: a newer item, another run and an empty inbox leave it unsaid.
    #[test]
    fn an_unread_count_says_a_begun_turn_only_for_the_notice_that_covered_it() {
        use crate::mesh_notice::{Outcome, Route, Seen, TellIdle};
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-wake-turn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        for id in ["a", "b"] {
            mesh.register(agora_mesh::broker::AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: "n1".into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        }
        let a = AgentId::new("a");
        let send = |body: &str| {
            mesh.mesh()
                .lock()
                .unwrap()
                .send_message(&AgentId::new("b"), "a", body, &[], None, 1_000)
                .unwrap();
        };
        let mut v = view("a", true, true);
        let says = |v: &AgentView| {
            let now = unread_now(&mesh, &[v], false).remove(0).1;
            (now.count, now.wake_turn)
        };
        const NOTHING: v1::UnreadWakeTurn = v1::UnreadWakeTurn::Unspecified;
        const STARTED: v1::UnreadWakeTurn = v1::UnreadWakeTurn::Started;
        send("one");
        let direct = mesh
            .unread_of(std::slice::from_ref(&a))
            .remove(0)
            .1
            .unwrap();
        let notices = mesh.notices();
        notices.set_policy(TellIdle::All);
        let seen = Seen {
            id: a.clone(),
            run: v.run_id,
            kind: v.kind.clone(),
            state: AgentState::Idle,
            route: Some(Route::Terminal),
            starting: false,
            waiting: false,
            unread: Some(direct),
            helper: true,
            turned: true,
            leader_known: false,
            direct_before_filter: None,
            enrolled: false,
            machine: false,
            input_at: None,
            no_leader: None,
        };
        let t0 = Instant::now();
        notices.tick(std::slice::from_ref(&seen), t0, 1_000);
        let minute = Duration::from_secs(60);
        let attempt = notices
            .tick(std::slice::from_ref(&seen), t0 + minute, 61_000)
            .remove(0);
        v.wake_started = true;
        assert_eq!(says(&v), (1, NOTHING), "the notice is not over");
        notices.finished(&attempt, Outcome::Typed, t0 + minute);
        assert_eq!(says(&v), (1, STARTED));
        let event = unread_changed(&a, unread_now(&mesh, &[&v], false).remove(0).1);
        assert!(matches!(event, Body::AgentUnreadChanged(u)
            if u.wake_turn == STARTED as i32 && u.wake_outcome == 0));
        v.wake_started = false;
        assert_eq!(says(&v), (1, NOTHING), "the run said nothing");
        v.wake_started = true;
        let run = v.run_id.replace([9; 16]);
        assert_eq!(says(&v), (1, NOTHING), "another run");
        v.run_id = run;
        send("two");
        assert_eq!(says(&v), (2, NOTHING), "a newer item no notice covered");
        {
            let shared = mesh.mesh();
            let mut m = shared.lock().unwrap();
            let last = m.inbox(&a, None, 50).unwrap().last().unwrap().id[2..]
                .parse()
                .unwrap();
            m.mark_read_upto(&a, last);
        }
        assert_eq!(says(&v), (0, NOTHING));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0147 Amendment A, with `agora-fake`-free agents (a mesh and views only): the node records an agent's unread count only
    /// for a hub that agreed on `mesh.unread.v1`. Two messages give one event with count 2 and the first one's time; a third within
    /// 5 s waits for its turn; a presence notice changes nothing; reading the inbox gives 0 at once; and a restart's announcement says
    /// each count that is not 0 again right after the agent's `AgentStarted` (which clears the hub's), so a resync never zeroes it.
    #[test]
    fn unread_counts_are_told_to_an_agreed_hub_and_said_again_after_a_restart() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("events"), "n1").unwrap();
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        let info = |id: &str| agora_mesh::broker::AgentInfo {
            id: AgentId::new(id),
            kind: "fixture".into(),
            node: "n1".into(),
            project: "p".into(),
            label: id.into(),
            worktree: String::new(),
            state: "idle".into(),
        };
        mesh.register(info("a")).unwrap();
        mesh.register(info("b")).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let send = |body: &str, at: u64| {
            mesh.mesh()
                .lock()
                .unwrap()
                .send_message(&b, "a", body, &[], None, at)
                .unwrap();
        };
        let views = [view("a", true, false), view("b", true, false)];
        let told = |mark: u64| -> Vec<(String, u32, u64)> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentUnreadChanged(u) => Some((u.agent_id, u.count, u.oldest_at_ms)),
                    _ => None,
                })
                .collect()
        };
        let sec = Duration::from_secs(1);
        let t0 = Instant::now();
        let mut feed = crate::unread_feed::UnreadFeed::new();
        send("one", 1_000);
        send("two", 2_000);
        // A hub that did not agree is told nothing.
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &views, t0);
        assert_eq!(told(mark), []);
        s.set_unread_link(true);
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + sec);
        assert_eq!(told(mark), [("a".to_string(), 2, 1_000)]);
        // A third message within 5 s waits; then the newest values, once.
        send("three", 3_000);
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 2 * sec);
        assert_eq!(told(mark), []);
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 6 * sec);
        assert_eq!(told(mark), [("a".to_string(), 3, 1_000)]);
        // A new run of the agent under the same id (a restart): its `AgentStarted` cleared the hub's count, so it is told again.
        let mut restarted = views.clone();
        restarted[0].restarts += 1;
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &restarted, t0 + 7 * sec);
        assert_eq!(told(mark), [("a".to_string(), 3, 1_000)]);
        let views = restarted;
        // A presence notice (another agent joins) is not unread.
        mesh.register(info("c")).unwrap();
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 12 * sec);
        assert_eq!(told(mark), []);
        // Reading the inbox (a page hands its whole range, as the `inbox` tool marks it): 0 at once.
        {
            let shared = mesh.mesh();
            let mut m = shared.lock().unwrap();
            let page = m.inbox(&a, None, 50).unwrap();
            let last: u64 = page.last().unwrap().id[2..].parse().unwrap();
            m.mark_read_upto(&a, last);
        }
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 13 * sec);
        assert_eq!(told(mark), [("a".to_string(), 0, 0)]);
        send("four", 4_000);
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 19 * sec);
        // A restart's announcement: the count again, after the agent's start; nothing for an agent with none.
        let mark = s.next_seq() - 1;
        s.node_online_with_runs("n1", views.iter());
        s.announce_present(&views, &[], Announce::Restart);
        restate_unread(&s, &mesh, &views);
        let order: Vec<String> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::NodeOnline(_) => Some("online".to_string()),
                Body::AgentStarted(e) => Some(format!("started {}", e.agent_id)),
                Body::AgentUnreadChanged(u) => Some(format!("unread {} {}", u.agent_id, u.count)),
                _ => None,
            })
            .collect();
        assert_eq!(order, ["online", "started a", "started b", "unread a 1"]);
        // A hub that does not agree (an older one on the next link) gets no restatement and no change, and the feed starts again.
        s.set_unread_link(false);
        let mark = s.next_seq() - 1;
        restate_unread(&s, &mesh, &views);
        send("five", 5_000);
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 30 * sec);
        assert_eq!(told(mark), []);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0175 decision 6 (t-6332 node step): the node records how mail reaches each running agent only for a hub that agreed on
    /// `mesh.reach.v1`: each agent's word at once, a change at most once every 5 s with the newest word, and after a restart's
    /// announcement every running agent's word again right after its `AgentStarted` (which clears the hub's). Words only.
    #[test]
    fn reach_is_told_to_an_agreed_hub_and_said_again_after_a_restart() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("events"), "n1").unwrap();
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        for id in ["a", "b"] {
            mesh.register(agora_mesh::broker::AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: "n1".into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        }
        // "c" runs but never joined the mesh: nothing is said of it.
        let views = [
            view("a", true, false),
            view("b", true, false),
            view("c", true, false),
        ];
        let told = |mark: u64| -> Vec<(String, String, String)> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentReachChanged(r) => Some((r.agent_id, r.reach, r.reason)),
                    _ => None,
                })
                .collect()
        };
        let w = |a: &str, r: &str| (a.to_string(), r.to_string(), String::new());
        let sec = Duration::from_secs(1);
        let t0 = Instant::now();
        let mut feed = crate::reach_feed::ReachFeed::new();
        // A hub that did not agree is told nothing.
        let mark = s.next_seq() - 1;
        look_for_reach(&mut feed, &mesh, &s, &views, t0);
        assert_eq!(told(mark), []);
        s.set_reach_link(true);
        look_for_reach(&mut feed, &mesh, &s, &views, t0 + sec);
        assert_eq!(told(mark), [w("a", "unread"), w("b", "unread")]);
        // Enrolled in standby within 5 s: it waits for its turn, then the newest word, once.
        mesh.set_standby([AgentId::new("a")].into_iter().collect());
        let mark = s.next_seq() - 1;
        look_for_reach(&mut feed, &mesh, &s, &views, t0 + 2 * sec);
        assert_eq!(told(mark), []);
        look_for_reach(&mut feed, &mesh, &s, &views, t0 + 6 * sec);
        look_for_reach(&mut feed, &mesh, &s, &views, t0 + 7 * sec);
        assert_eq!(told(mark), [w("a", "wake")]);
        // A restart's announcement: each running agent's word again, after its start.
        let mark = s.next_seq() - 1;
        s.node_online_with_runs("n1", views.iter());
        s.announce_present(&views, &[], Announce::Restart);
        restate_reach(&s, &mesh, &views);
        let order: Vec<String> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::NodeOnline(_) => Some("online".to_string()),
                Body::AgentStarted(e) => Some(format!("started {}", e.agent_id)),
                Body::AgentReachChanged(r) => Some(format!("reach {} {}", r.agent_id, r.reach)),
                _ => None,
            })
            .collect();
        assert_eq!(
            order,
            [
                "online",
                "started a",
                "started b",
                "started c",
                "reach a wake",
                "reach b unread"
            ]
        );
        // t-6402: "b"'s run ended by itself and it went dormant: `resume` once its exit is past (its `AgentExited` cleared the hub's),
        // said again after an announcement (whose `NodeOnline` clears a stopped agent's too), and cleared once it is forgotten.
        let ended = [view("a", true, false), view("b", false, false)];
        let until = now_ms() + 60_000;
        mesh.go_dormant(&AgentId::new("b"), "ended", [9; 16], until);
        let mark = s.next_seq() - 1;
        look_for_reach(&mut feed, &mesh, &s, &ended, t0 + 13 * sec);
        assert_eq!(told(mark), [w("b", "resume")]);
        let mark = s.next_seq() - 1;
        restate_reach(&s, &mesh, &ended);
        assert_eq!(told(mark), [w("a", "wake"), w("b", "resume")]);
        assert!(mesh.forget_dormant(&AgentId::new("b")));
        let mark = s.next_seq() - 1;
        look_for_reach(&mut feed, &mesh, &s, &ended, t0 + 14 * sec);
        assert_eq!(told(mark), [w("b", "")]);
        // A hub that does not agree (an older one on the next link) gets no restatement and no change.
        s.set_reach_link(false);
        let mark = s.next_seq() - 1;
        restate_reach(&s, &mesh, &views);
        mesh.set_standby(Default::default());
        look_for_reach(&mut feed, &mesh, &s, &views, t0 + 20 * sec);
        assert_eq!(told(mark), []);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-10646: a launch logs its `AgentStarted` on the control thread after the run is in the supervisor's list, so the node's look
    /// can tell the hub the agent's unread count and reach first. The hub drops both (the agent is unknown there, or stopped) or the
    /// start clears them. Both are told again after that start, once; a start with nothing told before it changes nothing. Red before
    /// the fix: the values were told once, before the start, and never again (`hub_dial`'s "the other agent can receive mail").
    #[test]
    fn values_told_before_an_agents_start_was_logged_are_told_again_after_it() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-told-early-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("events"), "n1").unwrap();
        s.set_unread_link(true);
        s.set_reach_link(true);
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        for id in ["a", "b"] {
            mesh.register(agora_mesh::broker::AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: "n1".into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        }
        mesh.mesh()
            .lock()
            .unwrap()
            .send_message(&AgentId::new("b"), "a", "kept for it", &[], None, 1_000)
            .unwrap();
        let views = [view("a", true, false)];
        let order = |mark: u64| -> Vec<String> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentStarted(e) => Some(format!("started {}", e.agent_id)),
                    Body::AgentUnreadChanged(u) => {
                        Some(format!("unread {} {}", u.agent_id, u.count))
                    }
                    Body::AgentReachChanged(r) => Some(format!("reach {} {}", r.agent_id, r.reach)),
                    _ => None,
                })
                .collect()
        };
        let (mut unread, mut reach) = (
            crate::unread_feed::UnreadFeed::new(),
            crate::reach_feed::ReachFeed::new(),
        );
        let mut look = |at: Instant| {
            forget_started(&s, &mut unread, &mut reach);
            look_for_unread(&mut unread, &mesh, &s, &views, at);
            look_for_reach(&mut reach, &mesh, &s, &views, at);
        };
        let sec = Duration::from_secs(1);
        let t0 = Instant::now();
        let mark = s.next_seq() - 1;
        // The look comes between the run's place in the list and its start's line in the log.
        look(t0);
        s.agent_started(&AgentId::new("a"), "p", "n1", "", "fixture");
        look(t0 + sec);
        // Nothing changed since: nothing more is told.
        look(t0 + 10 * sec);
        assert_eq!(
            order(mark),
            [
                "unread a 1",
                "reach a unread",
                "started a",
                "unread a 1",
                "reach a unread"
            ]
        );
        // Control: a start logged before any look is told after it once, as before.
        let mark = s.next_seq() - 1;
        s.agent_started(&AgentId::new("b"), "p", "n1", "", "fixture");
        let views_b = [view("a", true, false), view("b", true, false)];
        forget_started(&s, &mut unread, &mut reach);
        look_for_unread(&mut unread, &mesh, &s, &views_b, t0 + 11 * sec);
        look_for_reach(&mut reach, &mesh, &s, &views_b, t0 + 11 * sec);
        assert_eq!(order(mark), ["started b", "reach b unread"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0147 Amendment B: on a link that agreed `mesh.unread_keys.v1` too, a count carries the keys of the agent's newest unread
    /// items, newest first: a copy of a hub post the post's key, any other item a key salted by this node (the salt kept in its data
    /// folder); on a link that agreed only the count it carries none.
    #[test]
    fn unread_counts_carry_their_keys_only_on_a_link_that_agreed_on_them() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        const POST: &str = "5f0c2a9e7d3b41c8a6e1f4b2d9c07a13";
        const POST_KEY: u64 = 10_719_116_073_732_949_677;
        let dir = std::env::temp_dir().join(format!("agora-unread-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("events"), "n1").unwrap();
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        mesh.open_unread_salt(&data).unwrap();
        for id in ["a", "b"] {
            mesh.register(agora_mesh::broker::AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: "n1".into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        }
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let local = mesh
            .mesh()
            .lock()
            .unwrap()
            .send_message(&b, "a", "one", &[], None, 1_000)
            .unwrap();
        mesh.mesh()
            .lock()
            .unwrap()
            .deliver_remote_linked(
                "mac",
                "m1",
                &a,
                "two",
                &[],
                &agora_mesh::broker::PostLink {
                    post_id: POST,
                    ..Default::default()
                },
                "n1",
                2_000,
            )
            .unwrap();
        let views = [view("a", true, false)];
        let told = |mark: u64| -> Vec<(u32, Vec<u64>)> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentUnreadChanged(u) => Some((u.count, u.keys)),
                    _ => None,
                })
                .collect()
        };
        let sec = Duration::from_secs(1);
        let t0 = Instant::now();
        let mut feed = crate::unread_feed::UnreadFeed::new();
        s.set_unread_link(true);
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &views, t0);
        assert_eq!(told(mark), [(2, Vec::new())]);
        // The keys alone changing is a change, told once its 5 s are up.
        s.set_unread_keys_link(true);
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &views, t0 + 6 * sec);
        let salt = crate::unread_keys::open_salt(&data).unwrap();
        let local_key = crate::unread_keys::key(
            Some(&salt),
            &agora_mesh::broker::UnreadItem {
                number: local[2..].parse().unwrap(),
                post_id: None,
            },
        )
        .unwrap();
        assert_eq!(told(mark), [(2, vec![POST_KEY, local_key])]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-14604: the count of an idle agent says what kept the notice from it at the last look; it goes when the agent works.
    #[test]
    fn an_unread_count_says_what_stands_in_the_way_of_an_idle_agent() {
        use crate::mesh_notice::{Outcome, Route, Seen, Skip, TellIdle, GRACE};
        use agora_core::AgentState;
        use agora_protocol::v1::UnreadBox;
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-unread-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = EventSink::open(&dir.join("events"), "n1").unwrap();
        let mesh = crate::mesh_server::MeshServer::new(
            &dir.join("m"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        for id in ["a", "b"] {
            mesh.register(agora_mesh::broker::AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: "n1".into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        }
        mesh.mesh()
            .lock()
            .unwrap()
            .send_message(&AgentId::new("b"), "a", "one", &[], None, 1_000)
            .unwrap();
        let idle = crate::supervisor::AgentView {
            state: AgentState::Idle,
            ..view("a", true, false)
        };
        let t0 = Instant::now();
        let seen = Seen {
            id: idle.id.clone(),
            run: idle.run_id,
            kind: "codex".into(),
            state: AgentState::Idle,
            route: Some(Route::Terminal),
            starting: false,
            waiting: false,
            unread: mesh.unread_of(std::slice::from_ref(&idle.id)).remove(0).1,
            helper: true,
            turned: true,
            leader_known: false,
            direct_before_filter: None,
            enrolled: false,
            machine: false,
            input_at: None,
            no_leader: None,
        };
        let notices = mesh.notices();
        notices.set_policy(TellIdle::All);
        notices.tick(std::slice::from_ref(&seen), t0, 100_000);
        let attempt = notices
            .tick(std::slice::from_ref(&seen), t0 + GRACE, 100_000)
            .pop()
            .expect("a notice is due");
        notices.finished(&attempt, Outcome::Skipped(Skip::Narrow), t0 + GRACE);

        let told = |mark: u64| -> Vec<(u32, i32)> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentUnreadChanged(u) => Some((u.count, u.r#box)),
                    _ => None,
                })
                .collect()
        };
        let mut feed = crate::unread_feed::UnreadFeed::new();
        s.set_unread_link(true);
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, std::slice::from_ref(&idle), t0);
        assert_eq!(told(mark), [(1, UnreadBox::TooNarrow as i32)]);
        let works = crate::supervisor::AgentView {
            state: AgentState::Working,
            ..idle
        };
        let mark = s.next_seq() - 1;
        look_for_unread(&mut feed, &mesh, &s, &[works], t0 + Duration::from_secs(6));
        assert_eq!(told(mark), [(1, 0)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn launched(s: &EventSink, id: &str, terminal: bool) {
        s.agent_launched(
            &AgentId::new(id),
            "p",
            "n1",
            Path::new("/work/p"),
            Path::new(&format!("/wt/{id}")),
            &format!("agent/{id}"),
            "probe",
            terminal,
        );
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A ledger whose node stopped with `ids` running, opened again at 5000: each is interrupted.
    fn interrupted_ledger(dir: &Path, ids: &[&str]) -> Arc<crate::ledger::Ledger> {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let first = crate::ledger::Ledger::open(dir, 1).unwrap();
        for id in ids {
            first.observe(&started_body(id), 2);
        }
        first.flush().unwrap();
        drop(first);
        let ledger = Arc::new(crate::ledger::Ledger::open(dir, 5000).unwrap());
        assert_eq!(ledger.interrupted().len(), ids.len());
        ledger
    }

    fn started_body(id: &str) -> Body {
        Body::AgentStarted(v1::AgentStarted {
            agent_id: id.into(),
            project_id: "p".into(),
            node_id: "n1".into(),
            kind: "probe".into(),
            ..Default::default()
        })
    }

    /// Every `AgentInterrupted` said after `mark`: its agent, reason, code and time.
    fn reasons(s: &EventSink, mark: u64) -> Vec<(String, String, String, u64)> {
        said(s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentInterrupted(i) => Some((
                    i.agent_id,
                    i.not_brought_back,
                    i.not_brought_back_code,
                    i.interrupted_at_ms,
                )),
                _ => None,
            })
            .collect()
    }

    /// ADR-0205: the choice moved before the announcement brings back exactly the agents it brought back before, in the same order. The
    /// loop here is the one the node had; every mix of kind, session and last automatic resume, more of them than one start brings back.
    #[test]
    fn the_agents_a_start_brings_back_are_chosen_as_before() {
        use crate::daemon::workers::{auto_wanted, bring_back, real_folders};
        let now = 100 * AUTO_RESUME_COOLDOWN_MS;
        let agents: Vec<crate::ledger::Entry> = (0..60)
            .map(|n: u64| crate::ledger::Entry {
                agent_id: format!("agent-{n}"),
                kind: ["probe", "adapter"][usize::from(n % 7 == 3)].into(),
                folder: "/w/a".into(),
                session_id: if n % 5 == 4 { "" } else { "s" }.into(),
                auto_resumed_at_ms: match n % 4 {
                    0 => now - AUTO_RESUME_COOLDOWN_MS + 1,
                    1 => now - AUTO_RESUME_COOLDOWN_MS,
                    _ => 0,
                },
                interrupted_at_ms: now,
                ..Default::default()
            })
            .collect();
        let ask = crate::daemon::policy::ResumePolicy {
            set: true,
            ..Default::default()
        };
        let auto = crate::daemon::policy::ResumePolicy {
            set: true,
            auto: true,
            kinds: vec!["probe".into()],
            kinds_set: true,
            folders: vec![PathBuf::from("/w")],
            ..Default::default()
        };
        let mut seen = std::collections::BTreeSet::new();
        for (resume, all) in [
            (Default::default(), true),
            (Default::default(), false),
            (ask, true),
            (auto, false),
        ] {
            let mut waiting: Vec<String> = Vec::new();
            let mut counts = [0usize; 4];
            let real = real_folders(&resume, &agents, &[]);
            for e in &agents {
                if !auto_wanted(&resume, all, e, &[], &real) {
                    counts[0] += 1;
                } else if e.session_id.is_empty() {
                    counts[1] += 1;
                } else if now.saturating_sub(e.auto_resumed_at_ms) < AUTO_RESUME_COOLDOWN_MS {
                    counts[2] += 1;
                } else if waiting.len() >= AUTO_RESUME_TOTAL {
                    counts[3] += 1;
                } else {
                    waiting.push(e.agent_id.clone());
                }
            }
            let chosen = bring_back(&agents, &resume, all, &[], now);
            assert_eq!(Vec::from(chosen.waiting), waiting);
            let words: Vec<String> = chosen.left.iter().map(|(_, w)| w.said().0).collect();
            let count = |w: &str| words.iter().filter(|x| *x == w).count();
            assert_eq!(
                ["not_covered", "no_session", "cooldown", "over_limit"].map(count),
                counts
            );
            seen.extend(words);
        }
        assert_eq!(seen.len(), 4, "each reason was met: {seen:?}");
    }

    /// A terminal initially reported running at Attach. Move its exit across the point
    /// where the node clears the interruption, without a real process or a sleep.
    fn held_exit_at_reclaim(
        tag: &str,
        before: bool,
    ) -> (std::path::PathBuf, Arc<crate::ledger::Ledger>) {
        use crate::daemon::workers::reclaim_terminal;
        use crate::holder_link::AgentState::{Exited, Running};

        let dir = std::env::temp_dir().join(format!("agora-{tag}-{}", std::process::id()));
        let id = "agent-1";
        let ledger = interrupted_ledger(&dir, &[id]);
        let keeper = (4242, 99);
        assert!(ledger.set_holder(id, Some(keeper), 5001));
        ledger.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: "s-1".into(),
            }),
            5002,
        );
        let exit = Exited {
            code: Some(0),
            signal: None,
        };
        let holder = std::cell::Cell::new(Running);
        assert_eq!(holder.get(), Running);
        if before {
            holder.set(exit);
        }
        let taken = reclaim_terminal(&ledger, id, keeper, || {
            matches!(holder.get(), Exited { .. })
        });
        if taken {
            if !before {
                holder.set(exit);
            }
            assert_eq!(holder.get(), exit);
            ledger.observe(
                &Body::AgentExited(v1::AgentExited {
                    agent_id: id.into(),
                    exit_code: 0,
                    ..Default::default()
                }),
                5003,
            );
        }
        assert_eq!(taken, !before);
        (dir, ledger)
    }

    fn queued_for_resume(ledger: &crate::ledger::Ledger, now: u64) -> Vec<String> {
        use crate::daemon::workers::bring_back;
        bring_back(&ledger.interrupted(), &Default::default(), true, &[], now)
            .waiting
            .into()
    }

    #[test]
    fn t18602_an_exit_before_reclaim_leaves_one_resume_in_the_queue() {
        let (dir, ledger) = held_exit_at_reclaim("exit-before-reclaim", true);
        assert!(ledger.get("agent-1").unwrap().interrupted());
        assert_eq!(queued_for_resume(&ledger, now_ms()), ["agent-1"]);
        drop(ledger);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t18602_an_exit_after_reclaim_is_an_ordinary_end() {
        let (dir, ledger) = held_exit_at_reclaim("exit-after-reclaim", false);
        assert_eq!(ledger.get("agent-1").unwrap().end, crate::ledger::END_SELF);
        assert!(queued_for_resume(&ledger, now_ms()).is_empty());
        drop(ledger);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t18602_an_auto_resume_is_not_repeated_even_if_the_node_restarts() {
        use crate::daemon::workers::still_wanted;
        let (dir, ledger) = held_exit_at_reclaim("exit-reclaim-once", true);
        let now = 2 * AUTO_RESUME_COOLDOWN_MS;
        let ready = queued_for_resume(&ledger, now);
        assert_eq!(ready, ["agent-1"]);
        ledger.observe(&started_body(&ready[0]), now);
        ledger.mark_auto_resumed(&ready[0], now);
        assert!(still_wanted(&ledger, ready, &Default::default(), true, &[], now).is_empty());
        drop(ledger);

        let reopened = crate::ledger::Ledger::open(&dir, now + 1).unwrap();
        assert!(reopened.get("agent-1").unwrap().interrupted());
        assert!(queued_for_resume(&reopened, now + 1).is_empty());
        assert_eq!(
            queued_for_resume(&reopened, now + AUTO_RESUME_COOLDOWN_MS),
            ["agent-1"]
        );
        drop(reopened);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Exercise the whole terminal take-up, including the inbox of the interrupted run.
    /// The peer passes an already closed stream as its terminal and reports the end
    /// on List. No real process has to die at a particular instant.
    #[cfg(unix)]
    #[test]
    fn t18602_take_up_keeps_unread_mail_for_a_single_resume() {
        use crate::holder::{HolderHub, HolderSetup};
        use crate::holder_link::{self as link, Reply, Request};
        use std::sync::atomic::{AtomicUsize, Ordering};
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        let dir = std::env::temp_dir().join(format!("a62-{me}"));
        let _ = std::fs::remove_dir_all(&dir);
        let id = AgentId::new("agent-1");
        let project =
            agora_core::ProjectId::portable("12345678-1234-4234-8234-123456789abc").unwrap();
        let socket = link::socket_path(&dir);
        agora_platform::ensure_private_dir(socket.parent().unwrap()).unwrap();
        let key = [9u8; link::PROOF_KEY_LEN];
        agora_platform::write_private(&link::key_path(&socket), &key).unwrap();
        let listener = agora_platform::local_listen(&socket).unwrap();
        let peer = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let next = |s: &mut agora_platform::LocalStream| {
                link::read_frame(s, Duration::from_secs(10))
                    .ok()
                    .flatten()
                    .map(|(p, _)| Request::decode(&p).unwrap())
            };
            let Some(Request::Hello { version }) = next(&mut s) else {
                panic!("hello")
            };
            let Some(Request::Challenge { nonce }) = next(&mut s) else {
                panic!("challenge")
            };
            let hello = Reply::HelloOkProof {
                version,
                holder_pid: me,
                holder_start: start,
                proof: link::holder_proof(&key, &nonce, me, start),
            };
            link::write_frame(&mut s, &hello.encode(), None).unwrap();
            let info = |state| link::AgentInfo {
                agent: "agent-1".into(),
                pid: 123456789,
                state,
            };
            while let Some(request) = next(&mut s) {
                let reply = match request {
                    Request::Attach => {
                        let terminal = Reply::Terminal(link::TerminalInfo {
                            info: info(link::AgentState::Running),
                            buffer: Vec::new(),
                            buffer_dropped: false,
                        });
                        let (read, write) = std::os::unix::net::UnixStream::pair().unwrap();
                        drop(write);
                        let fd = agora_platform::TerminalHandle::from_owned_fd(read.into());
                        link::write_frame(&mut s, &terminal.encode(), Some(&fd)).unwrap();
                        Reply::AttachDone { count: 1 }
                    }
                    Request::AttachPipes => Reply::AttachDone { count: 0 },
                    Request::List => Reply::Agents(vec![info(link::AgentState::Exited {
                        code: Some(0),
                        signal: None,
                    })]),
                    _ => Reply::Ok,
                };
                if link::write_frame(&mut s, &reply.encode(), None).is_err() {
                    break;
                }
            }
        });
        let cfg = NodeConfig {
            resume_all: true,
            node_id: "n1".into(),
            socket: dir.join("node.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: dir.join("manifests"),
            projects: vec![],
            limits: Default::default(),
        };
        let shared = crate::shared_items::agent_servers_file(
            &cfg.data_dir.join(crate::shared_items::DIR),
            id.as_str(),
        );
        std::fs::create_dir_all(shared.parent().unwrap()).unwrap();
        std::fs::write(&shared, b"{}").unwrap();
        let ledger = crate::ledger::Ledger::open(&cfg.data_dir, 1).unwrap();
        let Body::AgentStarted(mut started) = started_body(id.as_str()) else {
            unreachable!()
        };
        let old_run = [1; 16];
        started.run_id = old_run.to_vec();
        started.project_id = project.to_string();
        started.start_grant_id = "0123456789abcdef0123456789abcdef".into();
        ledger.observe(&Body::AgentStarted(started), 2);
        ledger.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.as_str().into(),
                session_id: "s-1".into(),
            }),
            3,
        );
        let mut gone = agora_platform::process_identity(me).unwrap();
        gone.started += 1;
        assert!(ledger.set_process(id.as_str(), Some(gone), 0, 4));
        assert!(ledger.set_holder(id.as_str(), Some((me, start)), 4));
        let info = |id: &AgentId| agora_mesh::broker::AgentInfo {
            id: id.clone(),
            kind: "probe".into(),
            node: "n1".into(),
            project: project.to_string(),
            label: id.as_str().into(),
            worktree: String::new(),
            state: "idle".into(),
        };
        let open = || {
            let server =
                crate::mesh_server::MeshServer::new(&dir.join("m"), Default::default()).unwrap();
            server.open_inboxes(&cfg.data_dir).unwrap();
            server.mesh().lock().unwrap().reserve_ids(10_000, 1_000_000);
            server
        };
        let sender = AgentId::new("agent-2");
        {
            let old = open();
            for (who, run) in [(&id, old_run), (&sender, [2; 16])] {
                old.bind_handoff_run(who, &project.to_string(), Some(run));
                old.register(info(who)).unwrap();
            }
            old.mesh()
                .lock()
                .unwrap()
                .send_message(&sender, id.as_str(), "keep this", &[], None, now_ms())
                .unwrap();
            old.flush_inboxes();
        }
        let inbox = cfg
            .data_dir
            .join("inboxes")
            .join(crate::ledger::run_hex(&old_run));
        assert!(inbox.exists());
        ledger.flush().unwrap();
        drop(ledger);
        let ledger = Arc::new(crate::ledger::Ledger::open(&cfg.data_dir, 5000).unwrap());
        let mesh = Arc::new(open());
        mesh.bind_handoff_run(&sender, &project.to_string(), Some([2; 16]));
        mesh.register(info(&sender)).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n1"),
            restart: Default::default(),
            terminal: Default::default(),
            limits: Default::default(),
        });
        let exe = crate::supervisor::fake_agent_bin::path_buf();
        sup.register(agora_adapters::Manifest::parse(&format!(
            "kind = \"probe\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{exe:?}]\n[resume]\nargv = [{exe:?}, \"{{session_id}}\"]\n"
        )).unwrap());
        let runs = mesh.clone();
        sup.set_run_hook(Box::new(move |agent, project, run| {
            runs.bind_handoff_run(agent, project, run);
        }));
        let count = Arc::new(AtomicUsize::new(0));
        let launches = count.clone();
        let registry = mesh.clone();
        sup.set_launch_hook(Box::new(move |l| {
            assert!(!registry.is_registered(&l.id));
            registry
                .register(agora_mesh::broker::AgentInfo {
                    id: l.id.clone(),
                    kind: "probe".into(),
                    node: "n1".into(),
                    project: l.project.clone(),
                    label: "probe".into(),
                    worktree: String::new(),
                    state: "idle".into(),
                })
                .unwrap();
            launches.fetch_add(1, Ordering::SeqCst);
            None
        }));
        let abort = mesh.clone();
        let log = ledger.clone();
        sup.set_abort_hook(Box::new(move |id| abort.start_failed(id, &log)));
        let hub = Arc::new(HolderHub::new(HolderSetup {
            home: dir.clone(),
            exe: dir.join("unused"),
        }));
        let greeting = hub.greet_existing(Instant::now(), |_| false);
        super::WAIT_FOR_HELD_EXIT.set(true);
        let taken =
            crate::daemon::workers::take_up_held(&hub, greeting, &mut sup, &ledger, &cfg, &[]);
        super::WAIT_FOR_HELD_EXIT.set(false);
        assert!(taken.is_empty());
        assert_eq!(count.load(Ordering::SeqCst), 0);
        assert!(!mesh.is_registered(&id));
        assert!(sup.list().is_empty());
        assert!(sup.start_grant_of(&id).is_none());
        assert!(!shared.exists());
        assert!(ledger.get(id.as_str()).unwrap().interrupted());
        assert_eq!(queued_for_resume(&ledger, now_ms()), ["agent-1"]);
        assert!(inbox.exists());
        assert_eq!(
            mesh.plan_lost_mail(&ledger, "n1", &cfg.data_dir, now_ms(), &|kind| sup
                .resumable(kind))
                .unwrap(),
            0
        );
        mesh.sweep_inboxes(&ledger);
        assert!(inbox.exists());
        let token = mesh.begin_kept_resume(&id).unwrap();
        sup.restore(crate::supervisor::Restore {
            id: id.clone(),
            kind: "probe".into(),
            project: project.clone(),
            folder: dir.canonicalize().unwrap(),
            directory: true,
            branch: String::new(),
            session: Some("s-1".into()),
            carry_on: false,
            private_config: None,
            account: None,
            picked: false,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        sup.resume(&id, Instant::now()).unwrap();
        assert!(mesh.is_registered(&id));
        let run = sup.live_run_id(&id).unwrap();
        mesh.bind_handoff_run(&id, &project.to_string(), Some(run));
        assert!(mesh.adopt_kept(&id, token, run));
        assert!(!mesh.adopt_kept(&id, token, run));
        let page = mesh.mesh().lock().unwrap().inbox(&id, None, 50).unwrap();
        let bodies: Vec<_> = page
            .iter()
            .filter(|m| m.kind == "message")
            .map(|m| m.body.as_str())
            .collect();
        assert_eq!(bodies, ["keep this"]);
        assert!(matches!(
            sup.resume(&id, Instant::now()),
            Err(crate::supervisor::SupervisorError::StillRunning(_))
        ));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        sup.stop(&id).unwrap();
        drop(sup);
        drop(hub);
        peer.join().unwrap();
        drop(mesh);
        drop(ledger);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[derive(Clone, Copy)]
    enum PipeTakeUp {
        Before(i32),
        OtherProcess,
        After,
        Unknown,
        StopAsked,
    }

    #[cfg(unix)]
    struct PipeChild(std::process::Child);

    #[cfg(unix)]
    impl PipeChild {
        fn end(&mut self) {
            if self.0.try_wait().unwrap().is_none() {
                self.0.kill().unwrap();
            }
            self.0.wait().unwrap();
        }
    }

    #[cfg(unix)]
    impl Drop for PipeChild {
        fn drop(&mut self) {
            // A failed assertion must not leave the fake process behind.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Attach says Running. A test gate orders a real reader's confirmed exit
    /// before reclaim; no process has to die at a lucky instant.
    #[cfg(unix)]
    fn pipe_take_up(tag: &str, case: PipeTakeUp) {
        use crate::holder::{HolderHub, HolderSetup};
        use crate::holder_link::{self as link, Reply, Request};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        let child = std::process::Command::new(crate::supervisor::fake_agent_bin::path_buf())
            .arg("--linger")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let child = Arc::new(Mutex::new(PipeChild(child)));
        let process = agora_platform::process_identity(pid).unwrap();
        let old_run = crate::supervisor::held_run_of(&process).unwrap();
        let dir = std::env::temp_dir().join(format!("a48-{tag}-{me}"));
        let _ = std::fs::remove_dir_all(&dir);
        let id = AgentId::new("agent-1");
        let project =
            agora_core::ProjectId::portable("12345678-1234-4234-8234-123456789abc").unwrap();
        let socket = link::socket_path(&dir);
        agora_platform::ensure_private_dir(socket.parent().unwrap()).unwrap();
        let key = [9u8; link::PROOF_KEY_LEN];
        agora_platform::write_private(&link::key_path(&socket), &key).unwrap();
        let listener = agora_platform::local_listen(&socket).unwrap();
        let ended = Arc::new(AtomicBool::new(!matches!(
            case,
            PipeTakeUp::After | PipeTakeUp::Unknown
        )));
        let released = Arc::new(AtomicUsize::new(0));
        let holder_starts = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(Mutex::new(Vec::new()));
        let (peer_ended, peer_released, peer_starts, peer_order) = (
            ended.clone(),
            released.clone(),
            holder_starts.clone(),
            order.clone(),
        );
        let code = if let PipeTakeUp::Before(code) = case {
            code
        } else {
            0
        };
        let peer_child = child.clone();
        let peer = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let next = |s: &mut agora_platform::LocalStream| {
                link::read_frame(s, Duration::from_secs(10))
                    .ok()
                    .flatten()
                    .map(|(p, _)| Request::decode(&p).unwrap())
            };
            let Some(Request::Hello { version }) = next(&mut s) else {
                panic!("hello")
            };
            let Some(Request::Challenge { nonce }) = next(&mut s) else {
                panic!("challenge")
            };
            link::write_frame(
                &mut s,
                &Reply::HelloOkProof {
                    version,
                    holder_pid: me,
                    holder_start: start,
                    proof: link::holder_proof(&key, &nonce, me, start),
                }
                .encode(),
                None,
            )
            .unwrap();
            let info = |state| link::AgentInfo {
                agent: "agent-1".into(),
                pid,
                state,
            };
            let data = |state| link::PipeData {
                info: info(state),
                dropped: 0,
                eof: matches!(state, link::AgentState::Exited { .. }),
                seen: Vec::new(),
                fresh: Vec::new(),
            };
            while let Some(request) = next(&mut s) {
                let state = if peer_ended.load(Ordering::SeqCst) {
                    link::AgentState::Exited {
                        code: Some(code),
                        signal: None,
                    }
                } else {
                    link::AgentState::Running
                };
                let reply = match request {
                    Request::Attach => Reply::AttachDone { count: 0 },
                    Request::AttachPipes => {
                        link::write_frame(
                            &mut s,
                            &Reply::PipeData(data(link::AgentState::Running)).encode(),
                            None,
                        )
                        .unwrap();
                        Reply::AttachDone { count: 1 }
                    }
                    Request::PipeRead { .. }
                        if matches!(case, PipeTakeUp::Unknown)
                            && !peer_ended.load(Ordering::SeqCst) =>
                    {
                        Reply::Refused {
                            code: link::Refusal::Busy,
                            holder_version: link::LINK_VERSION_NEWEST,
                        }
                    }
                    Request::PipeRead { .. } => Reply::PipeData(data(state)),
                    Request::List => Reply::Agents(if peer_released.load(Ordering::SeqCst) == 0 {
                        vec![info(state)]
                    } else {
                        Vec::new()
                    }),
                    Request::Signal { .. } => {
                        peer_child.lock().unwrap().end();
                        peer_ended.store(true, Ordering::SeqCst);
                        peer_order.lock().unwrap().push("kill");
                        Reply::Ok
                    }
                    Request::Release { .. } => {
                        peer_released.fetch_add(1, Ordering::SeqCst);
                        peer_order.lock().unwrap().push("release");
                        Reply::Ok
                    }
                    Request::StartPipe(_) | Request::StartPipePassing { .. } => {
                        peer_starts.fetch_add(1, Ordering::SeqCst);
                        panic!("take-up must not start a second pipe agent")
                    }
                    _ => Reply::Ok,
                };
                if link::write_frame(&mut s, &reply.encode(), None).is_err() {
                    break;
                }
            }
        });
        let cfg = NodeConfig {
            resume_all: true,
            node_id: "n1".into(),
            socket: dir.join("node.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: dir.join("manifests"),
            projects: vec![],
            limits: Default::default(),
        };
        let shared = crate::shared_items::agent_servers_file(
            &cfg.data_dir.join(crate::shared_items::DIR),
            id.as_str(),
        );
        std::fs::create_dir_all(shared.parent().unwrap()).unwrap();
        std::fs::write(&shared, b"{}").unwrap();
        let git_dir = crate::gitconfig::directory(&cfg.data_dir);
        std::fs::create_dir_all(&git_dir).unwrap();
        let git_file = git_dir
            .canonicalize()
            .unwrap()
            .join("agent-0123456789abcdef0123456789abcdef");
        std::fs::write(&git_file, b"[user]\nname = test\n").unwrap();
        for copy in crate::gitconfig::companions(&git_file) {
            std::fs::write(copy, b"test").unwrap();
        }
        let ledger = crate::ledger::Ledger::open(&cfg.data_dir, 1).unwrap();
        let Body::AgentStarted(mut started) = started_body(id.as_str()) else {
            unreachable!()
        };
        started.run_id = old_run.to_vec();
        started.project_id = project.to_string();
        let folder = dir.canonicalize().unwrap().to_string_lossy().into_owned();
        let workspace_id = format!("directory:{folder}");
        ledger.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: workspace_id.clone(),
                node_id: "n1".into(),
                project_id: project.to_string(),
                path: folder.clone(),
                git_root: folder,
                branch: String::new(),
                managed_worktree: false,
                files_changed: 0,
            }),
            2,
        );
        ledger.observe(
            &Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: id.as_str().into(),
                workspace_id,
            }),
            2,
        );
        ledger.observe(&Body::AgentStarted(started), 2);
        ledger.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.as_str().into(),
                session_id: "s-1".into(),
            }),
            3,
        );
        let mut recorded = process;
        if matches!(case, PipeTakeUp::OtherProcess) {
            recorded.started += 1;
        }
        assert!(ledger.record_held_adapter(
            id.as_str(),
            &crate::ledger::HeldAdapterRecord {
                run: old_run,
                holder: (me, start),
                process: recorded,
                since_ms: 0,
                session: "s-1",
                capabilities: &[],
                launched_level: Some("worktree"),
                next_level: "worktree",
                held: Some((false, Some(&git_file))),
            },
            4
        ));
        if matches!(case, PipeTakeUp::StopAsked) {
            ledger.ask_stop(&[id.as_str()], 5);
        }
        ledger.flush().unwrap();
        drop(ledger);
        let ledger = Arc::new(crate::ledger::Ledger::open(&cfg.data_dir, 5000).unwrap());
        let info = |id: &AgentId| agora_mesh::broker::AgentInfo {
            id: id.clone(),
            kind: "probe".into(),
            node: "n1".into(),
            project: project.to_string(),
            label: id.as_str().into(),
            worktree: String::new(),
            state: "idle".into(),
        };
        let open = || {
            let server =
                crate::mesh_server::MeshServer::new(&dir.join("m"), Default::default()).unwrap();
            server.open_inboxes(&cfg.data_dir).unwrap();
            server.mesh().lock().unwrap().reserve_ids(10_000, 1_000_000);
            server
        };
        let sender = AgentId::new("agent-2");
        {
            let old = open();
            for (who, run) in [(&id, old_run), (&sender, [2; 16])] {
                old.bind_handoff_run(who, &project.to_string(), Some(run));
                old.register(info(who)).unwrap();
            }
            old.mesh()
                .lock()
                .unwrap()
                .send_message(&sender, id.as_str(), "keep this", &[], None, now_ms())
                .unwrap();
            old.flush_inboxes();
        }
        let inbox = cfg
            .data_dir
            .join("inboxes")
            .join(crate::ledger::run_hex(&old_run));
        assert!(inbox.exists());
        let mesh = Arc::new(open());
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n1"),
            restart: Default::default(),
            terminal: Default::default(),
            limits: Default::default(),
        });
        let command = serde_json::to_string(&[
            crate::supervisor::fake_agent_bin::path(),
            "--adapter".into(),
        ])
        .unwrap();
        sup.register(agora_adapters::Manifest::parse(&format!(
            "kind = \"probe\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        )).unwrap());
        let runs = mesh.clone();
        sup.set_run_hook(Box::new(move |agent, project, run| {
            runs.bind_handoff_run(agent, project, run)
        }));
        let launches = Arc::new(AtomicUsize::new(0));
        let (launched, registry, launch_order) = (launches.clone(), mesh.clone(), order.clone());
        sup.set_launch_hook(Box::new(move |l| {
            registry
                .register(agora_mesh::broker::AgentInfo {
                    id: l.id.clone(),
                    kind: "probe".into(),
                    node: "n1".into(),
                    project: l.project.clone(),
                    label: "probe".into(),
                    worktree: String::new(),
                    state: "idle".into(),
                })
                .unwrap();
            launched.fetch_add(1, Ordering::SeqCst);
            launch_order.lock().unwrap().push("bind");
            None
        }));
        let abort = mesh.clone();
        let log = ledger.clone();
        sup.set_abort_hook(Box::new(move |id| abort.start_failed(id, &log)));
        let hub = Arc::new(HolderHub::new(HolderSetup {
            home: dir.clone(),
            exe: dir.join("unused"),
        }));
        let greeting = hub.greet_existing(Instant::now(), |_| false);
        let gated_child = child.clone();
        super::END_HELD_PIPE_CHILD.with(|end| {
            *end.borrow_mut() = Some(Box::new(move || gated_child.lock().unwrap().end()));
        });
        super::WAIT_FOR_HELD_PIPE_EXIT.set(matches!(
            case,
            PipeTakeUp::Before(_) | PipeTakeUp::OtherProcess
        ));
        let taken =
            crate::daemon::workers::take_up_held(&hub, greeting, &mut sup, &ledger, &cfg, &[]);
        super::WAIT_FOR_HELD_PIPE_EXIT.set(false);
        super::END_HELD_PIPE_CHILD.with(|end| {
            end.borrow_mut().take();
        });
        if matches!(case, PipeTakeUp::After | PipeTakeUp::Unknown) {
            assert_eq!(taken.len(), 1);
            assert!(sup.list().iter().any(|v| v.id == id && v.running));
            assert!(!ledger.get(id.as_str()).unwrap().interrupted());
            assert!(queued_for_resume(&ledger, now_ms()).is_empty());
            assert_eq!(released.load(Ordering::SeqCst), 0);
            // Only now does it end: the successful reclaim is an ordinary end.
            child.lock().unwrap().end();
            ended.store(true, Ordering::SeqCst);
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                let events = sup.tick(Instant::now());
                if events
                    .iter()
                    .any(|e| matches!(e, SupervisorEvent::Exited { agent, .. } if *agent == id))
                {
                    ledger.observe(
                        &Body::AgentExited(v1::AgentExited {
                            agent_id: id.as_str().into(),
                            exit_code: 0,
                            ..Default::default()
                        }),
                        now_ms(),
                    );
                    break;
                }
                assert!(Instant::now() < until, "pipe exit was not processed");
                std::thread::yield_now();
            }
            assert_eq!(
                ledger.get(id.as_str()).unwrap().end,
                crate::ledger::END_SELF
            );
            assert!(queued_for_resume(&ledger, now_ms()).is_empty());
        } else {
            assert!(
                taken.is_empty(),
                "a confirmed exit must not be announced as taken up"
            );
            assert!(sup.list().is_empty());
            assert!(!mesh.is_registered(&id));
            assert_eq!(launches.load(Ordering::SeqCst), 0);
            assert!(
                released.load(Ordering::SeqCst) > 0,
                "old holder id must be released before resume"
            );
            if matches!(case, PipeTakeUp::StopAsked) {
                assert!(crate::daemon::workers::still_wanted(
                    &ledger,
                    vec![id.as_str().to_string()],
                    &Default::default(),
                    true,
                    &[],
                    now_ms()
                )
                .is_empty());
                assert!(ledger.get(id.as_str()).unwrap().stop_asked);
            } else {
                assert!(ledger.get(id.as_str()).unwrap().interrupted());
                assert_eq!(queued_for_resume(&ledger, now_ms()), ["agent-1"]);
                assert!(!shared.exists());
                let wrong = matches!(case, PipeTakeUp::OtherProcess);
                assert_eq!(
                    git_file.exists(),
                    wrong,
                    "only the recorded process's Git file goes"
                );
                for copy in crate::gitconfig::companions(&git_file) {
                    assert_eq!(copy.exists(), wrong);
                }
                assert!(inbox.exists());
                assert_eq!(
                    mesh.plan_lost_mail(&ledger, "n1", &cfg.data_dir, now_ms(), &|kind| sup
                        .resumable(kind))
                        .unwrap(),
                    0
                );
                mesh.sweep_inboxes(&ledger);
                assert!(inbox.exists());
                let token = mesh.begin_kept_resume(&id).unwrap();
                sup.restore(crate::supervisor::Restore {
                    id: id.clone(),
                    kind: "probe".into(),
                    project: project.clone(),
                    folder: dir.canonicalize().unwrap(),
                    directory: true,
                    branch: String::new(),
                    session: Some("s-1".into()),
                    carry_on: false,
                    private_config: None,
                    account: None,
                    picked: false,
                    fork_of: None,
                    moved: None,
                })
                .unwrap();
                assert!(released.load(Ordering::SeqCst) > 0);
                sup.resume(&id, Instant::now()).unwrap();
                let run = sup.live_run_id(&id).unwrap();
                mesh.bind_handoff_run(&id, &project.to_string(), Some(run));
                assert!(mesh.adopt_kept(&id, token, run));
                assert!(!mesh.adopt_kept(&id, token, run));
                let page = mesh.mesh().lock().unwrap().inbox(&id, None, 50).unwrap();
                let bodies: Vec<_> = page
                    .iter()
                    .filter(|m| m.kind == "message")
                    .map(|m| m.body.as_str())
                    .collect();
                assert_eq!(bodies, ["keep this"]);
                assert!(matches!(
                    sup.resume(&id, Instant::now()),
                    Err(crate::supervisor::SupervisorError::StillRunning(_))
                ));
                assert_eq!(launches.load(Ordering::SeqCst), 1);
                let order = order.lock().unwrap();
                assert!(
                    order.iter().position(|v| *v == "release").unwrap()
                        < order.iter().position(|v| *v == "bind").unwrap()
                );
                drop(order);
                let now = now_ms();
                ledger.observe(&started_body(id.as_str()), now);
                ledger.mark_auto_resumed(id.as_str(), now);
                assert!(crate::daemon::workers::still_wanted(
                    &ledger,
                    vec![id.as_str().to_string()],
                    &Default::default(),
                    true,
                    &[],
                    now
                )
                .is_empty());
                sup.stop(&id).unwrap();
            }
        }
        assert_eq!(holder_starts.load(Ordering::SeqCst), 0);
        drop(sup);
        drop(hub);
        peer.join().unwrap();
        drop(mesh);
        drop(ledger);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_clean_exit_during_pipe_take_up_keeps_one_resume_and_unread_mail() {
        pipe_take_up("clean", PipeTakeUp::Before(0));
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_crash_during_pipe_take_up_keeps_one_resume_and_unread_mail() {
        pipe_take_up("crash", PipeTakeUp::Before(7));
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_different_process_keeps_its_git_file() {
        pipe_take_up("other", PipeTakeUp::OtherProcess);
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_pipe_exit_after_reclaim_is_an_ordinary_end() {
        pipe_take_up("after", PipeTakeUp::After);
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_passing_pipe_read_refusal_does_not_restart_the_agent() {
        pipe_take_up("unknown", PipeTakeUp::Unknown);
    }

    #[cfg(unix)]
    #[test]
    fn t18948_a_stop_asked_for_before_take_up_does_not_resume() {
        pipe_take_up("stop", PipeTakeUp::StopAsked);
    }

    /// ADR-0060 Amendment D: an agent whose last state could not be written is not brought back by itself, whatever the setting, neither
    /// at once nor in a later round.
    #[test]
    fn an_agent_with_a_late_state_is_not_brought_back_by_itself() {
        use crate::daemon::workers::{bring_back, still_wanted};
        let dir = std::env::temp_dir().join(format!("agora-late-{}", std::process::id()));
        let ledger = interrupted_ledger(&dir, &["agent-1", "agent-2"]);
        for id in ["agent-1", "agent-2"] {
            ledger.observe(
                &Body::AgentSessionReported(v1::AgentSessionReported {
                    agent_id: id.into(),
                    session_id: "s-1".into(),
                }),
                5001,
            );
        }
        let mut agents = ledger.interrupted();
        assert_eq!(agents.len(), 2);
        let ids = || vec!["agent-1".to_string(), "agent-2".to_string()];
        let none = Default::default();
        let before = bring_back(&agents, &none, true, &[], now_ms());
        assert_eq!((Vec::from(before.waiting), before.late), (ids(), vec![]));
        assert_eq!(
            still_wanted(&ledger, ids(), &none, true, &[], now_ms()),
            ids()
        );
        agents[0].state_late = true;
        let chosen = bring_back(&agents, &none, true, &[], now_ms());
        assert_eq!(Vec::from(chosen.waiting), ["agent-2"]);
        assert_eq!(chosen.late, ["agent-1"]);
        assert!(chosen.left.is_empty());
        ledger.mark_state_late("agent-1", true);
        assert_eq!(
            still_wanted(&ledger, ids(), &none, true, &[], now_ms()),
            ["agent-2"]
        );
    }

    /// t-15523: an agent taken back at the session's end is offered at the next start and never brought back by itself, neither by
    /// the start's own resume nor as a put-back's readied helper; the other agent is, as before.
    #[test]
    fn an_agent_taken_back_at_the_session_end_is_not_brought_back_by_itself() {
        use crate::daemon::workers::{bring_back, still_wanted};
        let dir = std::env::temp_dir().join(format!("agora-session-end-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = crate::ledger::Ledger::open(&dir, 1).unwrap();
        for id in ["agent-1", "agent-2"] {
            first.observe(&started_body(id), 2);
            first.observe(
                &Body::AgentSessionReported(v1::AgentSessionReported {
                    agent_id: id.into(),
                    session_id: "s-1".into(),
                }),
                3,
            );
        }
        first.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
            7_000,
        );
        assert_eq!(first.take_back_session_ends(10_000), ["agent-1"]);
        first.flush().unwrap();
        drop(first);
        let ledger = Arc::new(crate::ledger::Ledger::open(&dir, 60_000).unwrap());
        let agents = ledger.interrupted();
        assert_eq!(agents.len(), 2);
        let none = Default::default();
        let chosen = bring_back(&agents, &none, true, &[], now_ms());
        assert_eq!(Vec::from(chosen.waiting), ["agent-2"]);
        assert_eq!(chosen.session, ["agent-1"]);
        assert!(chosen.late.is_empty() && chosen.left.is_empty());
        let ids = vec!["agent-1".to_string(), "agent-2".to_string()];
        assert_eq!(
            still_wanted(&ledger, ids, &none, true, &[], now_ms()),
            ["agent-2"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0210: a node that stops says nothing more of its pauses: the stop it broke off reads as over, with agents "not stopped".
    #[test]
    fn a_node_on_its_way_down_says_no_state_of_a_pause() {
        let s = sink("pause-down");
        let ledger = interrupted_ledger(&s.dir.join("ledger"), &["agent-1"]);
        let pauses = crate::pause_run::PauseRun::default();
        pauses.restore([("p-1", "agent-1", false)], Instant::now());
        let said = |stopping: bool| {
            let mark = s.next_seq() - 1;
            let stop = AtomicBool::new(stopping);
            pausing::say_changes(&pauses, &ledger, &s, &stop, Instant::now());
            s.events_after(mark).len()
        };
        assert_eq!((said(true), said(false)), (0, 0), "taken, and not said");
        pauses.restore([("p-1", "agent-2", false)], Instant::now());
        assert_eq!(said(false), 1);
    }

    /// ADR-0210: an announcement says each pause as it was said last, and the last ones that ended with it: a hub that lost only the end of
    /// one would show it for ever.
    #[test]
    fn a_resync_says_the_pauses_again_and_the_last_that_ended() {
        use v1::AgentsPausePhase as Phase;
        let s = sink("pause-resync");
        let say = |id: &str, phase: Phase| {
            s.agents_pause_changed(v1::AgentsPauseChanged {
                pause_id: id.into(),
                phase: phase as i32,
                ..Default::default()
            });
        };
        say("open", Phase::Waiting);
        for i in 0..10 {
            say(&format!("p-{i}"), Phase::Waiting);
            say(&format!("p-{i}"), Phase::Cancelled);
        }
        say("open", Phase::Asking);
        let after = |mark: u64| -> Vec<(String, Phase)> {
            let events = s.events_after(mark).into_iter();
            events
                .filter_map(|e| match e.body {
                    Some(Body::AgentsPauseChanged(p)) => Some((p.pause_id.clone(), p.phase())),
                    _ => None,
                })
                .collect()
        };
        let mut want: Vec<(String, Phase)> = (2..10)
            .map(|i| (format!("p-{i}"), Phase::Cancelled))
            .collect();
        want.push(("open".into(), Phase::Asking));
        let mark = s.next_seq() - 1;
        s.announce_present(&[], &[], Announce::Present);
        assert_eq!(after(mark), want);
        let mark = s.next_seq() - 1;
        s.restate_pauses();
        assert_eq!(after(mark), want);
    }

    /// ADR-0205: what a start said of an agent it did not bring back is said again, the same, by every later announcement; an agent
    /// that started meanwhile is said no more, and one a person stopped has no reason.
    #[test]
    fn a_resync_says_the_reason_again() {
        use crate::ledger::NotBroughtBack;
        let s = sink("reason-resync");
        let dir = s.dir.join("ledger");
        let ledger = interrupted_ledger(&dir, &["agent-1", "agent-2", "agent-3"]);
        let sup = Arc::new(Mutex::new(Supervisor::new(SupervisorConfig {
            node: NodeId::new("n1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        })));
        for id in ["agent-1", "agent-2", "agent-3"] {
            ledger.set_not_brought_back(id, NotBroughtBack::Cooldown);
        }
        s.set_announcer(node_announcer(
            "n1".into(),
            sup,
            Arc::new(crate::approvals::NodeApprovals::new(
                "n1",
                Box::new(crate::approvals::DenyAll),
            )),
            Arc::clone(&ledger),
            Vec::new(),
            None,
            Box::new(|| {}),
        ));
        ledger.observe(&started_body("agent-2"), 6000);
        ledger.ask_stop(&["agent-3"], 6000);
        for how in [Announce::Present, Announce::Restart] {
            let mark = s.next_seq() - 1;
            s.announce_as(how);
            assert_eq!(
                reasons(&s, mark),
                [
                    ("agent-1".into(), "cooldown".into(), String::new(), 5000),
                    ("agent-3".into(), String::new(), String::new(), 5000),
                ],
                "{how:?}"
            );
        }
    }

    /// ADR-0205: a refused bring-back is said for the same interruption with its code; never for an agent that has started again, one
    /// whose start the supervisor holds and has not recorded yet (a person's Resume at the same moment), or one a person stopped.
    #[test]
    fn a_refusal_is_said_only_while_the_agent_is_still_interrupted() {
        use crate::daemon::workers::say_not_brought_back;
        use crate::ledger::NotBroughtBack;
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let s = sink("reason-refused");
        let repo = s.dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let exe = crate::supervisor::fake_agent_bin::path_buf();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"probe\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{exe:?}]\n"
            ))
            .unwrap(),
        );
        let held = sup
            .start(
                &crate::supervisor::StartRequest {
                    kind: "probe".into(),
                    checkout: repo.clone(),
                    worktree_root: s.dir.join("wt"),
                    name: "held".into(),
                    base: None,
                },
                Instant::now(),
            )
            .unwrap();
        let ids = [held.as_str(), "agent-51", "agent-52", "agent-53"];
        let ledger = interrupted_ledger(&s.dir.join("ledger"), &ids);
        ledger.observe(&started_body("agent-52"), 6000);
        ledger.ask_stop(&["agent-53"], 6000);
        let sup = Mutex::new(sup);
        let mark = s.next_seq() - 1;
        for id in ids {
            say_not_brought_back(
                &sup,
                &s,
                &ledger,
                id,
                NotBroughtBack::Refused(agora_protocol::ErrorCode::AgentFolderChanged),
            );
        }
        let _ = sup.lock().unwrap().stop(&held);
        assert_eq!(
            reasons(&s, mark),
            [(
                "agent-51".into(),
                "refused".into(),
                "agent.folder_changed".into(),
                5000
            )]
        );
    }

    /// A node that says its waiting requests again says them oldest first, each with the time it was asked, whatever their ids: the hub
    /// keeps their age and their order.
    #[test]
    fn waiting_requests_are_said_again_oldest_first_with_the_time_they_were_asked() {
        let s = sink("restated-requests");
        let approvals =
            crate::approvals::NodeApprovals::new("n1", Box::new(crate::approvals::DenyAll));
        let now = now_ms();
        let agent = AgentId::new("agent-1");
        let mut asked: Vec<(String, u64)> = (1..=8u64)
            .map(|i| {
                // The later the call, the earlier its time: the order must come from the time, not from the calls or the ids.
                let at = now - i * 60_000;
                let p = approvals
                    .request(&agent, &format!("a-{i}"), "shell.exec", "ls", at)
                    .unwrap();
                (p.id, at)
            })
            .collect();
        asked.reverse();
        let mark = s.next_seq() - 1;
        approvals.announce_waiting(|p| s.approval_requested(p));
        let said: Vec<(String, u64)> = s
            .events_after(mark)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(Body::ApprovalRequested(r)) => Some((r.approval_id, e.at_ms)),
                _ => None,
            })
            .collect();
        assert_eq!(said, asked);
        // A time this clock has not reached yet (it was set back), and none at all: now.
        let mut p = approvals.waiting().remove(0);
        for at in [now + 3_600_000, 0] {
            p.requested_ms = at;
            let mark = s.next_seq() - 1;
            s.approval_requested(&p);
            let e = s.events_after(mark).remove(0);
            assert!(e.at_ms >= now && e.at_ms <= now_ms(), "{at}: {}", e.at_ms);
        }
    }

    /// #1150 (review of #1216, N3): a request decided while an announcement runs (after it read what to say, before it records) is
    /// never stated again after its `ApprovalResolved`, whatever kind it is; a request still waiting is stated. The announcer is the
    /// one the node installs, paused where it has read the supervisor and the ledger.
    #[test]
    fn a_request_decided_during_an_announcement_is_not_restated_after_its_decision() {
        use std::sync::mpsc;
        let dir = std::env::temp_dir().join(format!("agora-announce-{}-race", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sink = Arc::new(EventSink::open(&dir.join("events"), "n1").unwrap());
        let sup = Arc::new(Mutex::new(Supervisor::new(SupervisorConfig {
            node: NodeId::new("n1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        })));
        let approvals = Arc::new(crate::approvals::NodeApprovals::new(
            "n1",
            Box::new(crate::approvals::DenyAll),
        ));
        let ledger = Arc::new(crate::ledger::Ledger::open(&dir, 1).unwrap());
        let agent = AgentId::new("agent-1");
        let decided = approvals
            .request(&agent, "a-1", "shell.exec", "rm -rf build", now_ms())
            .unwrap();
        let waits = approvals
            .request(&agent, "a-2", "file.write", "notes.md", now_ms())
            .unwrap();
        sink.approval_requested(&decided);
        sink.approval_requested(&waits);
        let (reached_tx, reached_rx) = mpsc::channel();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        sink.set_announcer(node_announcer(
            "n1".into(),
            sup,
            Arc::clone(&approvals),
            ledger,
            Vec::new(),
            None,
            Box::new(move || {
                let _ = reached_tx.send(());
                let _ = go_rx.lock().unwrap().recv();
            }),
        ));
        let mark = sink.next_seq() - 1;
        let announcing = {
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || sink.announce())
        };
        reached_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the announcement reached its pause");
        // A decision while the announcement is paused: its request leaves the queue, then its resolution is recorded.
        assert!(approvals.take_pending(&decided.id));
        sink.approval_resolved(&decided.id, true, "dev-1");
        go_tx.send(()).unwrap();
        announcing.join().unwrap();
        let said = said(&sink, mark);
        let resolved_at = said
            .iter()
            .position(|b| matches!(b, Body::ApprovalResolved(r) if r.approval_id == decided.id))
            .expect("the decision is recorded");
        let restated: Vec<usize> = said
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b, Body::ApprovalRequested(r) if r.approval_id == decided.id))
            .map(|(i, _)| i)
            .collect();
        assert!(
            restated.iter().all(|i| *i < resolved_at),
            "the decided request was stated again after its decision: {said:?}"
        );
        assert!(
            said.iter()
                .any(|b| matches!(b, Body::ApprovalRequested(r) if r.approval_id == waits.id)),
            "the request still waiting is stated: {said:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An agent taken up from the holder, or said again by an announcement, is stated with where its state came from.
    #[test]
    fn a_restated_agent_says_where_its_state_came_from() {
        let s = sink("reported");
        let mut own = view("own", true, false);
        own.reported = true;
        let mut seen = view("seen", true, true);
        seen.state = AgentState::Working;
        let mark = s.next_seq() - 1;
        s.agent_taken_up(&own, None);
        s.announce_present(&[seen], &[], Announce::Present);
        let states: Vec<(String, bool)> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentStateChanged(c) => Some((c.agent_id, c.reported)),
                _ => None,
            })
            .collect();
        assert_eq!(states, [("own".into(), true), ("seen".into(), false)]);
    }

    /// ADR-0060 Amendment C: an exit offers a person a restart while the ledger keeps the run, and a Resume of its own session only
    /// when the node holds a session id and the agent's kind can continue one.
    #[test]
    fn an_exit_offers_a_restart_and_a_resume_only_for_a_kind_that_can_continue() {
        let s = sink("restart-offer");
        let dir = std::env::temp_dir().join(format!(
            "agora-announce-{}-restart-offer-ledger",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = std::sync::Arc::new(crate::ledger::Ledger::open(&dir, 1).unwrap());
        s.set_ledger(std::sync::Arc::clone(&ledger));
        for id in ["resumes", "kind-cannot", "no-session"] {
            launched(&s, id, true);
        }
        for id in ["resumes", "kind-cannot"] {
            ledger.observe(
                &Body::AgentSessionReported(v1::AgentSessionReported {
                    agent_id: id.into(),
                    session_id: "sess-1".into(),
                }),
                2,
            );
        }
        let mark = s.next_seq() - 1;
        for (id, kind_resumes) in [
            ("resumes", true),
            ("kind-cannot", false),
            ("no-session", true),
        ] {
            s.record_exit(&AgentId::new(id), 0, true, kind_resumes, false);
        }
        let offers: Vec<(String, bool, bool)> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentExited(x) => Some((x.agent_id, x.restartable, x.resumable)),
                _ => None,
            })
            .collect();
        assert_eq!(
            offers,
            [
                ("resumes".to_string(), true, true),
                ("kind-cannot".to_string(), true, false),
                ("no-session".to_string(), true, false),
            ]
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stop that cancels a pending restart (the agent's process exited, and its exit and terminal's close were recorded) records
    /// no second `AgentExited` or `TerminalClosed`; a stop of a running agent records both.
    #[test]
    fn a_stop_during_a_pending_restart_says_no_second_exit() {
        let s = sink("stop-pending");
        launched(&s, "crashed", true);
        launched(&s, "running", true);
        let views = [view("crashed", false, true), view("running", false, true)];
        let mark = s.next_seq() - 1;
        s.supervisor_events(
            &[
                SupervisorEvent::Exited {
                    agent: AgentId::new("crashed"),
                    status: agora_platform::ExitStatus {
                        code: Some(1),
                        signal: None,
                    },
                },
                SupervisorEvent::Stopped {
                    agent: AgentId::new("crashed"),
                    already_ended: true,
                },
                SupervisorEvent::Stopped {
                    agent: AgentId::new("running"),
                    already_ended: false,
                },
            ],
            &views,
        );
        let ends: Vec<String> = said(&s, mark)
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentExited(x) => Some(format!("exited {} {}", x.agent_id, x.exit_code)),
                Body::TerminalClosed(t) => Some(format!("closed {}", t.terminal_id)),
                _ => None,
            })
            .collect();
        assert_eq!(
            ends,
            [
                "exited crashed 1".to_string(),
                format!(
                    "closed {}",
                    crate::control::terminal_id_of(&AgentId::new("crashed"))
                ),
                format!("exited running {}", crate::ledger::STOPPED_ON_REQUEST),
                format!(
                    "closed {}",
                    crate::control::terminal_id_of(&AgentId::new("running"))
                ),
            ]
        );
    }

    /// ADR-0055 section 2: without `NodeOnline` every agent of this process is stated once. An ended one gets `AgentExited` with
    /// the last exit code recorded for it (the stop convention `i32::MIN` when none was) and `TerminalClosed` if it had a terminal;
    /// a running one is announced as before. With `NodeOnline` (ADR-0054) ended agents are not mentioned.
    #[test]
    fn ended_agents_are_stated_with_their_recorded_exit_and_terminal() {
        let s = sink("ended");
        launched(&s, "crashed", true);
        launched(&s, "stopped", true);
        launched(&s, "chat", false);
        launched(&s, "kept", true);
        let views = [
            view("crashed", false, true),
            view("stopped", false, true),
            view("chat", false, false),
            view("never", false, false),
            view("kept", true, true),
        ];
        s.supervisor_events(
            &[
                SupervisorEvent::Exited {
                    agent: AgentId::new("crashed"),
                    status: agora_platform::ExitStatus {
                        code: Some(3),
                        signal: None,
                    },
                },
                SupervisorEvent::Exited {
                    agent: AgentId::new("chat"),
                    status: agora_platform::ExitStatus {
                        code: None,
                        signal: Some(9),
                    },
                },
                SupervisorEvent::Stopped {
                    agent: AgentId::new("stopped"),
                    already_ended: false,
                },
            ],
            &views,
        );
        let mark = s.next_seq() - 1;
        s.announce_present(&views, &[], Announce::Present);
        let present = said(&s, mark);
        let exits: Vec<(&str, i32)> = present
            .iter()
            .filter_map(|b| match b {
                Body::AgentExited(x) => Some((x.agent_id.as_str(), x.exit_code)),
                _ => None,
            })
            .collect();
        assert_eq!(
            exits,
            [
                ("crashed", 3),
                ("stopped", i32::MIN),
                ("chat", -9),
                ("never", i32::MIN)
            ]
        );
        let closed: Vec<&str> = present
            .iter()
            .filter_map(|b| match b {
                Body::TerminalClosed(t) => Some(t.terminal_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            closed,
            ["t-crashed", "t-stopped"],
            "only those with a terminal"
        );
        let started: Vec<&str> = present
            .iter()
            .filter_map(|b| match b {
                Body::AgentStarted(a) => Some(a.agent_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(started, ["kept"]);
        assert!(!present.iter().any(|b| matches!(b, Body::NodeOnline(_))));

        let mark = s.next_seq() - 1;
        s.announce_present(&views, &[], Announce::Restart);
        assert!(!said(&s, mark)
            .iter()
            .any(|b| matches!(b, Body::AgentExited(_) | Body::TerminalClosed(_))));
    }

    /// ADR-0104 decision 2 (#930): `AgentStarted.same_process` is set where the node re-states a process it announced before under the
    /// id (a take-up from the holder, an announcement of either kind) and never for a new start or a resume, whose counters start
    /// again.
    #[test]
    fn only_a_restatement_of_the_same_process_says_so() {
        let s = sink("same-process");
        let starts = |mark: u64| -> Vec<(String, bool)> {
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::AgentStarted(a) => Some((a.agent_id, a.same_process)),
                    _ => None,
                })
                .collect()
        };
        let views = [view("a", true, false), view("b", true, false)];
        let mark = s.next_seq() - 1;
        launched(&s, "a", false);
        s.agent_started(&AgentId::new("b"), "p", "n1", "/wt/b", "probe");
        s.supervisor_events(
            &[
                SupervisorEvent::Started {
                    agent: AgentId::new("a"),
                },
                SupervisorEvent::Resumed {
                    agent: AgentId::new("b"),
                    native: true,
                },
            ],
            &views,
        );
        assert!(
            starts(mark).iter().all(|(_, same)| !same),
            "{:?}",
            starts(mark)
        );

        let mark = s.next_seq() - 1;
        s.agent_taken_up(&views[0], None);
        assert_eq!(starts(mark), [("a".to_string(), true)]);
        for how in [Announce::Present, Announce::Restart] {
            let mark = s.next_seq() - 1;
            s.announce_present(&views, &[], how);
            assert_eq!(
                starts(mark),
                [("a".to_string(), true), ("b".to_string(), true)]
            );
        }
    }

    /// #902: an adapter's agent the node gave up on is reported as exited without a `TerminalClosed` (it never had a terminal); a terminal
    /// agent that just ended (its view no longer has a terminal open) still gets one.
    #[test]
    fn a_chat_agent_given_up_on_closes_no_terminal() {
        let s = sink("gave-up-terminal");
        let mut chat = view("chat", false, false);
        chat.level = agora_core::IntegrationLevel::L3Adapter;
        let views = [chat, view("term", false, true)];
        let mark = s.next_seq() - 1;
        let status = agora_platform::ExitStatus {
            code: Some(137),
            signal: None,
        };
        s.supervisor_events(
            &[
                SupervisorEvent::Exited {
                    agent: AgentId::new("chat"),
                    status,
                },
                SupervisorEvent::Exited {
                    agent: AgentId::new("term"),
                    status,
                },
            ],
            &views,
        );
        let got: Vec<String> = said(&s, mark)
            .iter()
            .filter_map(|b| match b {
                Body::AgentExited(x) => Some(format!("exited {} {}", x.agent_id, x.exit_code)),
                Body::TerminalClosed(t) => Some(format!("closed {}", t.terminal_id)),
                _ => None,
            })
            .collect();
        assert_eq!(got, ["exited chat 137", "exited term 137", "closed t-term"]);
    }

    /// #902 (RM-13): the node's notices in a chat agent's conversation: a restart with its attempt, the give-up with the restarts and
    /// the exit code only when it is known; nothing for a terminal agent or for another event.
    #[test]
    fn a_chat_agent_hears_of_its_restarts_and_of_the_give_up() {
        let board = crate::chat::ChatBoard::new();
        let mut chat = view("chat", false, false);
        chat.level = agora_core::IntegrationLevel::L3Adapter;
        chat.restarts = 5;
        let mut acp = view("acp", false, false);
        acp.level = agora_core::IntegrationLevel::L2Acp;
        let views = [chat, acp, view("term", false, true)];
        let id = |a: &str| AgentId::new(a);
        for e in [
            SupervisorEvent::Restarting {
                agent: id("chat"),
                attempt: 2,
                after: std::time::Duration::from_secs(1),
            },
            SupervisorEvent::GaveUp {
                agent: id("chat"),
                exit_code: Some(3),
            },
            SupervisorEvent::GaveUp {
                agent: id("acp"),
                exit_code: None,
            },
            SupervisorEvent::Restarting {
                agent: id("term"),
                attempt: 1,
                after: std::time::Duration::from_secs(1),
            },
            SupervisorEvent::GaveUp {
                agent: id("term"),
                exit_code: Some(1),
            },
            SupervisorEvent::Stopped {
                agent: id("chat"),
                already_ended: false,
            },
        ] {
            restart_notice(&board, &e, &views, 7);
        }
        let notices = |a: &str| -> Vec<(String, Vec<(String, String)>)> {
            board
                .snapshot(&id(a))
                .into_iter()
                .map(|e| {
                    let mut p: Vec<_> = e.params.into_iter().collect();
                    p.sort();
                    (e.code, p)
                })
                .collect()
        };
        let kv = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(
            notices("chat"),
            [
                ("adapter.restarting".to_string(), vec![kv("attempt", "2")]),
                (
                    "adapter.gave_up".to_string(),
                    vec![kv("exit_code", "3"), kv("restarts", "5")]
                ),
            ]
        );
        assert_eq!(
            notices("acp"),
            [("adapter.gave_up".to_string(), vec![kv("restarts", "0")])]
        );
        assert!(notices("term").is_empty());
    }

    /// ADR-0055 section 2: the last 256 resolved approvals are said again, oldest first, so one answered inside the lost window
    /// does not stay listed as waiting. Saying them again does not change what is kept.
    #[test]
    fn the_last_resolved_approvals_are_said_again_and_the_ring_is_bounded() {
        let s = sink("resolved");
        for i in 0..300 {
            s.approval_resolved(&format!("ap-{i}"), i % 2 == 0, "dev");
        }
        let restated = |how| {
            let mark = s.next_seq() - 1;
            s.announce_present(&[], &[], how);
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::ApprovalResolved(r) => Some(r),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = restated(Announce::Present);
        assert_eq!(first.len(), RESOLVED_KEPT);
        let ids: Vec<String> = first.iter().map(|r| r.approval_id.clone()).collect();
        assert_eq!(
            ids,
            (44..300).map(|i| format!("ap-{i}")).collect::<Vec<_>>()
        );
        assert!(first.iter().all(|r| r.signer_device_id == "dev"
            && r.approved == r.approval_id[3..].parse::<u32>().unwrap().is_multiple_of(2)));
        assert_eq!(restated(Announce::Present), first, "the ring did not move");
        assert!(restated(Announce::Restart).is_empty());
    }

    /// ADR-0041 Amendment C (t-3922): how the machine gates typing is said when it changes and restated by every announcement, the
    /// last one only (as the trusted devices), so one lost with the rest is not wrong until the next change; none before it was said.
    #[test]
    fn the_typing_mode_is_said_and_every_announcement_restates_the_last_one() {
        use agora_protocol::v1::{NodeTyping, NodeTypingMode};
        let s = sink("typing");
        let restated = |how| {
            let mark = s.next_seq() - 1;
            s.announce_present(&[], &[], how);
            said(&s, mark)
                .into_iter()
                .filter_map(|b| match b {
                    Body::NodeTyping(t) => Some(t),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(restated(Announce::Present).is_empty(), "not said yet");
        let free = NodeTyping {
            mode: NodeTypingMode::Free.into(),
            reason: String::new(),
        };
        let unread = NodeTyping {
            mode: NodeTypingMode::Unread.into(),
            reason: "policy.unreadable".into(),
        };
        let mark = s.next_seq() - 1;
        s.node_typing(free);
        s.node_typing(unread.clone());
        assert_eq!(
            said(&s, mark)
                .into_iter()
                .filter(|b| matches!(b, Body::NodeTyping(_)))
                .count(),
            2,
            "each change is one event"
        );
        assert_eq!(restated(Announce::Present), std::slice::from_ref(&unread));
        assert_eq!(restated(Announce::Restart), [unread]);
    }

    /// t-13685: the last word about the standby's readiness is said again by an announcement, so one lost with the rest is not wrong.
    #[test]
    fn an_announcement_restates_whether_a_standby_could_take_over() {
        use agora_protocol::v1::{StandbyReady, StandbyReadyChanged};
        let s = sink("standby-ready");
        let restated = || {
            let mark = s.next_seq() - 1;
            s.announce_present(&[], &[], Announce::Present);
            let ready = |b| match b {
                Body::StandbyReadyChanged(r) => Some(r),
                _ => None,
            };
            said(&s, mark)
                .into_iter()
                .filter_map(ready)
                .collect::<Vec<_>>()
        };
        assert!(restated().is_empty(), "not said yet");
        let is = |state: StandbyReady, reason: &str| StandbyReadyChanged {
            state: state.into(),
            reason: reason.into(),
            checked_at_ms: 9,
        };
        s.standby_ready(is(StandbyReady::No, "no_commit"));
        s.standby_ready(is(StandbyReady::Yes, ""));
        assert_eq!(restated(), [is(StandbyReady::Yes, "")]);
    }

    #[test]
    fn the_nodes_own_binary_is_named_only_when_its_folder_is_not_on_path() {
        // ADR-0069.
        let dir = std::env::temp_dir().join(format!("agora-binpath-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("agora");
        std::fs::write(&exe, b"").unwrap();
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        let off = |p: Option<&std::ffi::OsStr>, cwd: Option<&Path>| super::off_path(&exe, p, cwd);
        assert_eq!(off(Some(&path(&[&other])), None), Some(exe.clone()));
        assert_eq!(off(None, None), Some(exe.clone()));
        assert_eq!(off(Some(&path(&[&other, &bin])), None), None);
        // The same folder spelled another way (`bin/.`) is still on PATH.
        assert_eq!(off(Some(&path(&[&bin.join(".")])), None), None);
        // An empty entry is the current folder (`PATH=:/usr/bin`, the node started from its own folder; review of #598).
        let empty_first = std::env::join_paths([Path::new(""), other.as_path()]).unwrap();
        assert_eq!(off(Some(&empty_first), Some(&bin)), None);
        assert_eq!(off(Some(&empty_first), Some(&other)), Some(exe.clone()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_nodes_private_paths_are_its_whole_home_or_what_is_known_to_be_its() {
        let cfg = |data: &str, worktrees: &str| NodeConfig {
            resume_all: false,
            node_id: "n".into(),
            socket: PathBuf::from("/h/node.sock"),
            data_dir: PathBuf::from(data),
            worktree_root: PathBuf::from(worktrees),
            manifests_dir: PathBuf::from("/h/manifests"),
            projects: vec![],
            limits: NodeLimits::default(),
        };
        // Made absolute as the node makes them (on Windows `/h` is `D:\h`).
        let a = |p: &str| std::path::absolute(p).unwrap();
        // The usual layout: the whole home (its worktrees are opened again per agent by the profile).
        let p = node_private_paths(&cfg("/h/data", "/h/worktrees"));
        assert_eq!(p, [a("/h")]);
        // Worktrees elsewhere, data beside the control socket (second review of #477, 3): still the whole home.
        let p = node_private_paths(&cfg("/h/data", "/w"));
        assert_eq!(p, [a("/h")]);
        // The user's home is never taken for the node's (third review of #477): `--data ~/x --socket ~/y`.
        if let Some(u) = crate::usage_files::home_dir() {
            let mut c = cfg("/x", "/w");
            c.data_dir = u.join("x");
            c.socket = u.join("y");
            let p = node_private_paths(&c);
            assert!(!p.contains(&u), "{p:?}");
            assert!(p.contains(&u.join("x")), "{p:?}");
        }
        // Nor one that holds a project the node serves.
        let mut c = cfg("/h/data", "/h/worktrees");
        c.projects = vec!["/h/repo".into()];
        assert!(!node_private_paths(&c).contains(&a("/h")));
        // A relative home is made absolute (second review of #477, 4), not dropped.
        let rel = node_private_paths(&cfg("h/data", "h/worktrees"));
        assert_eq!(
            rel[0],
            std::env::current_dir().unwrap().join("h"),
            "{rel:?}"
        );
        // Data and worktrees elsewhere: only what is known to be the node's.
        let odd = node_private_paths(&cfg("/srv/agora-data", "/w"));
        for want in ["/srv/agora-data", "/h/node.sock", "/h/m", "/h/manifests"] {
            assert!(odd.contains(&a(want)), "{want}: {odd:?}");
        }
        assert!(!odd.iter().any(|x| x.starts_with(a("/w"))), "{odd:?}");
    }

    /// ADR-0019 Amendment A: `update.channel` is stable unless it says exactly `preview`, `update.auto` off unless it says `stable` or
    /// `preview`; a typo never widens and is a line not understood.
    #[test]
    fn the_update_lines_never_widen_on_a_typo() {
        use crate::daemon::UpdateAuto as A;
        let dir = std::env::temp_dir().join(format!("policy-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            read_policy(&file)
        };
        let none = read_policy(&dir.join("absent"));
        assert_eq!((none.update_preview, none.update_auto), (false, A::Off));
        let p = read("update.channel = preview\nupdate.auto = \"stable\"\n");
        assert_eq!(
            (p.update_preview, p.update_auto, p.problems.len()),
            (true, A::Stable, 0)
        );
        assert_eq!(read("update.auto = preview\n").update_auto, A::Preview);
        let typo = read("update.channel = beta\nupdate.auto = yes\n");
        assert_eq!(
            (typo.update_preview, typo.update_auto, typo.problems.len()),
            (false, A::Off, 2)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_policy_file_that_is_not_understood_forbids_skipping_permissions() {
        use crate::launch_options::SkipPermissions as S;
        let dir = std::env::temp_dir().join(format!("policy-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            let p = read_policy(&file);
            (p.skip_permissions, p.problems)
        };
        // No file: the maintainer's default.
        assert_eq!(read_policy(&dir.join("absent")).skip_permissions, S::Allow);
        // #1133: the registry line; anything but `on` or `off` switches the registry's kinds off and is a problem.
        let reg = |text: &str| {
            let f = dir.join("registry-policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        assert!(!read_policy(&dir.join("absent")).registry.off);
        // ADR-0112: `mesh.fleet` is on unless the line says exactly `true`; a typo turns it off, like `mesh.remote`.
        assert!(read_policy(&dir.join("absent")).mesh_fleet);
        assert!(reg("mesh.fleet = true\n").mesh_fleet);
        assert!(!reg("mesh.fleet = false\n").mesh_fleet);
        // ADR-0131: `mesh.take_next` is off unless the line says exactly `true`.
        assert!(!read_policy(&dir.join("absent")).take_next);
        assert!(reg("mesh.take_next = true\n").take_next);
        assert!(!reg("mesh.take_next = ture\n").take_next);
        // ADR-0167: `mesh.standby` is on unless it says off; a word it does not know turns it off and is a problem.
        assert!(read_policy(&dir.join("absent")).mesh_standby);
        assert!(reg("mesh.standby = on\n").mesh_standby);
        assert!(!reg("mesh.standby = off\n").mesh_standby);
        let standby_typo = reg("mesh.standby = onn\n");
        assert!(!standby_typo.mesh_standby && !standby_typo.problems.is_empty());
        // ADR-0167 Amendment A: `mesh.wake_terminal` is `leader` unless it says off or any; a word it does not know turns it off and
        // is a problem.
        use crate::mesh_notice::WakeTerminal;
        assert_eq!(
            read_policy(&dir.join("absent")).wake_terminal,
            WakeTerminal::Leader
        );
        assert_eq!(
            reg("mesh.wake_terminal = off\n").wake_terminal,
            WakeTerminal::Off
        );
        assert_eq!(
            reg("mesh.wake_terminal = \"any\"\n").wake_terminal,
            WakeTerminal::Any
        );
        let wake_typo = reg("mesh.wake_terminal = on\n");
        assert!(wake_typo.wake_terminal == WakeTerminal::Off && !wake_typo.problems.is_empty());
        // t-15546: the quiet time and the wakes an hour: today's numbers unless a value within the bounds is written.
        let numbers = |p: &Policy| (p.wake_quiet.as_secs(), p.wakes_per_hour);
        assert_eq!(numbers(&read_policy(&dir.join("absent"))), (120, 20));
        let set = reg("mesh.wake_quiet = \"5m\"\nmesh.wakes_per_hour = 40\n");
        assert_eq!(numbers(&set), (300, 40));
        assert!(set.problems.is_empty());
        let out = reg("mesh.wake_quiet = 5s\nmesh.wakes_per_hour = 61\n");
        assert_eq!((numbers(&out), out.problems.len()), ((120, 20), 2));
        // ADR-0167 Amendment D: `mesh.peer_mail` is on unless it says off; a word it does not know turns it off.
        assert!(read_policy(&dir.join("absent")).peer_mail);
        assert!(reg("mesh.peer_mail = on\n").peer_mail);
        let peer_off = reg("mesh.peer_mail = off\n");
        assert!(!peer_off.peer_mail && peer_off.problems.is_empty());
        let peer_typo = reg("mesh.peer_mail = onn\n");
        assert!(!peer_typo.peer_mail && !peer_typo.problems.is_empty());
        // t-6322 (ADR-0167 Amendment B): `mesh.wake_resume`, the same words and the same rule, apart from `mesh.wake_terminal`.
        assert_eq!(
            read_policy(&dir.join("absent")).wake_resume,
            WakeTerminal::Leader
        );
        let resume_any = reg("mesh.wake_resume = any\nmesh.wake_terminal = off\n");
        assert_eq!(
            (resume_any.wake_resume, resume_any.wake_terminal),
            (WakeTerminal::Any, WakeTerminal::Off)
        );
        assert_eq!(
            reg("mesh.wake_resume = off\n").wake_resume,
            WakeTerminal::Off
        );
        let resume_typo = reg("mesh.wake_resume = yes\n");
        assert!(resume_typo.wake_resume == WakeTerminal::Off && !resume_typo.problems.is_empty());
        let fleet_typo = reg("mesh.fleet = flase\n");
        assert!(!fleet_typo.mesh_fleet && fleet_typo.problems.is_empty());
        assert!(reg("agents.registry = off\n").registry.off);
        // ADR-0118 step 4: a hooks file of an agent not taken up is swept; another file is left alone.
        let hooks = dir.join("hooks-sweep");
        std::fs::create_dir_all(&hooks).unwrap();
        let (leaf1, leaf2) = (
            "agent-1.0123456789abcdef.json",
            "agent-2.fedcba9876543210.json",
        );
        // t-19338: and the second file of a run, which a kept agent was started naming.
        let seconds =
            |agent: &str| ["powershell", "direct"].map(|e| hooks.join(format!("{agent}.{e}.json")));
        for f in seconds("agent-1").iter().chain(&seconds("agent-2")) {
            std::fs::write(f, "{}").unwrap();
        }
        for f in ["agent-1.json", "agent-2.json", "notes.txt", leaf1, leaf2] {
            std::fs::write(hooks.join(f), "{}").unwrap();
        }
        sweep_hooks_files(&hooks, |a| a == "agent-2");
        assert!(!hooks.join("agent-1.json").exists() && !hooks.join(leaf1).exists());
        assert!(hooks.join("agent-2.json").exists() && hooks.join("notes.txt").exists());
        // t-10581 S3: a confined Windows run's file of a kept agent is kept with it.
        assert!(hooks.join(leaf2).exists());
        assert!(seconds("agent-1").iter().all(|f| !f.exists()));
        assert!(seconds("agent-2").iter().all(|f| f.exists()));
        // t-14134: the mesh settings folder of an agent the node no longer knows goes; one that does not say whose it is stays.
        let sessions = dir.join("sessions-sweep");
        let made = [
            "peer-1a.agent-1",
            "peer-1b.agent-2",
            "resume-agent-1",
            "resume-agent-2",
            "peer-1c",
            "a.b",
        ];
        for f in made {
            std::fs::create_dir_all(sessions.join(f)).unwrap();
            std::fs::write(sessions.join(f).join(".agora-mcp.json"), "{}").unwrap();
        }
        std::fs::write(sessions.join("note.agent-1"), "").unwrap();
        sweep_session_folders(&sessions, |id| id == "agent-2");
        let there: Vec<bool> = made.iter().map(|f| sessions.join(f).exists()).collect();
        assert_eq!(there, [false, true, false, true, true, true]);
        assert!(sessions.join("note.agent-1").exists());
        sweep_session_folders(&dir.join("absent"), |_| false);
        // ADR-0133 decision 4: only https origins, normalised; anything else adds nothing and is a problem.
        let urls = reg("share.secret_urls = https://MCP.example.com/mcp, \"https://b.example:8443\", http://c.example\n");
        assert_eq!(
            urls.share
                .secret_urls
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["https://b.example:8443", "https://mcp.example.com"]
        );
        assert_eq!(urls.problems.len(), 1);
        assert!(read_policy(&dir.join("absent"))
            .share
            .secret_urls
            .is_empty());
        // ADR-0118: on by default; `off` and a typo switch it off.
        assert!(read_policy(&dir.join("absent")).self_report);
        assert!(!reg("agents.self_report = off\n").self_report);
        assert!(!reg("agents.self_report = of\n").self_report);
        assert!(reg("agents.self_report = on\n").self_report);
        assert!(!reg("agents.registry = on\n").registry.off);
        let typo = reg("agents.registry = of\n");
        assert!(typo.registry.off && !typo.problems.is_empty());
        let deny = reg("agents.registry.deny = registry-gemini, registry-goose\n").registry;
        assert!(!deny.off);
        assert_eq!(deny.deny.len(), 2);
        // #1133 review F4: quotes are taken off, a second line adds to the first, and a name that is no registry kind is a problem.
        let quoted = reg("agents.registry.deny = \"registry-gemini\"\nagents.registry.deny = 'registry-goose'\nagents.registry = \"off\"\n");
        assert!(quoted.problems.is_empty(), "{:?}", quoted.problems);
        assert!(quoted.registry.off);
        assert_eq!(
            quoted
                .registry
                .deny
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["registry-gemini", "registry-goose"]
        );
        let unknown = reg("agents.registry.deny = registry-gemni\n");
        assert_eq!(unknown.problems.len(), 1, "{:?}", unknown.problems);
        assert!(unknown.registry.deny.contains("registry-gemni"));
        assert_eq!(read("mesh.remote = true\n"), (S::Allow, vec![]));
        assert_eq!(read("skip_permissions = \"forbid\"\n").0, S::Forbid);
        assert_eq!(
            read("skip_permissions = \"confined_only\"\n").0,
            S::ConfinedOnly
        );
        assert_eq!(read("skip_permissions = \"allow\"\n").0, S::Allow);
        // A typo'd key, a line without `=`: forbid, and said.
        assert_eq!(
            read("skip_permission = forbid\n"),
            (S::Forbid, vec!["skip_permission".to_string()])
        );
        assert_eq!(read("skip_permissions allow\n").0, S::Forbid);
        assert_eq!(
            read("skip_permissions = allow\nsandbx = worktree\n").0,
            S::Forbid
        );
        // An existing file that cannot be read (here: a folder): forbid.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir_all(&file).unwrap();
        let p = read_policy(&file);
        assert_eq!(
            (p.skip_permissions, p.problems),
            (S::Forbid, vec!["unreadable".to_string()])
        );
        // ...and no agent starts (ADR-0047 decision 1); one that got past would be held to the strictest level, never to none.
        assert!(p.sandbox.is_unreadable());
        // ...and no terminal agent is woken by the machine's line (ADR-0167 Amendment A).
        assert_eq!(p.wake_terminal, crate::mesh_notice::WakeTerminal::Off);
        // ...and no agent at work is told of its equals' messages (Amendment D).
        assert!(!p.peer_mail);
        // ...and no ended agent is resumed for mail (t-6322, Amendment B).
        assert_eq!(p.wake_resume, crate::mesh_notice::WakeTerminal::Off);
        assert_eq!(
            p.sandbox.for_agent("p", "k").level,
            crate::sandbox::Level::WorktreeOffline
        );
        assert!(!read_policy(&dir.join("absent")).sandbox.is_unreadable());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0089 decision 7: the transcripts folder is among the paths the node protects for every confined agent (a confined agent
    /// that tries to read one is in `tests/sandboxed_agent.rs`).
    #[test]
    fn the_transcripts_folder_is_among_the_paths_confinement_protects() {
        // Built from the (absolute) temporary folder, so the same on every OS: a data folder in the node's own home, and one elsewhere.
        let tmp = std::env::temp_dir().join(format!("agora-test-private-{}", std::process::id()));
        let home = tmp.join("agora-home");
        for data in [home.join("data"), tmp.join("elsewhere").join("data")] {
            let cfg = NodeConfig {
                resume_all: false,
                node_id: "n".into(),
                socket: home.join("run").join("n.sock"),
                data_dir: data.clone(),
                worktree_root: home.join("worktrees"),
                manifests_dir: home.join("manifests"),
                projects: vec![],
                limits: crate::supervisor::NodeLimits::default(),
            };
            // `node_private_paths` makes every path absolute, so compare the same way.
            let transcripts =
                std::path::absolute(data.join(crate::transcript::TRANSCRIPTS_DIR)).unwrap();
            assert!(
                node_private_paths(&cfg)
                    .iter()
                    .any(|p| transcripts.starts_with(p)),
                "{}",
                data.display()
            );
        }
    }

    /// ADR-0089 decision 2: the history bounds come from the policy, never past their caps; a value that is not a number keeps the
    /// default and is a line the node did not understand.
    #[test]
    fn read_policy_bounds_the_chat_history() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-history-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        assert_eq!(
            read_policy(&file).history,
            crate::transcript::Limits::default()
        );
        std::fs::write(
            &file,
            "chat.history_max_bytes = 1048576
chat.history_days = 7
",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!((p.history.max_bytes, p.history.days), (1 << 20, 7));
        assert!(p.problems.is_empty());
        std::fs::write(
            &file,
            "chat.history_max_bytes = 99999999999
chat.history_days = 365
",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!(
            (p.history.max_bytes, p.history.days),
            (
                crate::transcript::DEFAULT_MAX_BYTES,
                crate::transcript::DEFAULT_DAYS
            )
        );
        std::fs::write(
            &file,
            "chat.history_days = a week
",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!(p.history.days, crate::transcript::DEFAULT_DAYS);
        assert_eq!(p.problems.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0088 decision 3: the owner names privileged preview ports and ports never forwarded; an entry not understood adds nothing
    /// and is a line not understood.
    #[test]
    fn read_policy_reads_the_preview_ports() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-preview-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        assert_eq!(read_policy(&file).preview_ports, Default::default());
        std::fs::write(
            &file,
            "preview.privileged_ports = 80, 443\npreview.denied_ports = \"5432, 9000-9100\"\n",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!(
            p.preview_ports
                .privileged
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [80, 443]
        );
        assert_eq!(p.preview_ports.denied, [(5432, 5432), (9000, 9100)]);
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        // 8080 is not privileged, 0 is no port, a range must run upwards, and words are no ports: each adds nothing.
        std::fs::write(
            &file,
            "preview.privileged_ports = 8080, 0, http, '443'\npreview.denied_ports = 9100-9000, 70000, 22\n",
        )
        .unwrap();
        let p = read_policy(&file);
        // What is not understood adds nothing to the privileged ports (the rest still count) and denies every port.
        assert_eq!(
            p.preview_ports
                .privileged
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [443]
        );
        assert_eq!(p.preview_ports.denied, [(22, 22)]);
        assert!(p.preview_ports.deny_all);
        assert_eq!(p.problems.len(), 2);
        // ADR-0088 Amendment B: the node's noticing of listening ports is on unless the owner says `off`; another value keeps it on
        // and is a line not understood.
        assert!(!read_policy(&dir.join("none")).preview_ports.notice_off);
        for (line, off, problems) in [
            ("preview.notice_ports = off\n", true, 0),
            ("preview.notice_ports = \"off\"\n", true, 0),
            ("preview.notice_ports = on\n", false, 0),
            ("preview.notice_ports = no\n", false, 1),
        ] {
            std::fs::write(&file, line).unwrap();
            let p = read_policy(&file);
            assert_eq!(p.preview_ports.notice_off, off, "{line}");
            assert_eq!(p.problems.len(), problems, "{line}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_policy_handles_overlapping_device_projects_key_without_panicking() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-device-projects-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        std::fs::write(
            &file,
            "device.projects = p1\ndevice..projects = p2\ndevice.dev1.projects = p1, p2\n",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!(p.problems, vec!["device.projects".to_string()]);
        assert_eq!(
            p.skip_permissions,
            crate::launch_options::SkipPermissions::Forbid
        );
        assert!(!p.device_projects.contains_key(""));
        assert!(p
            .device_projects
            .get("dev1")
            .is_some_and(|s| s.contains("p1") && s.contains("p2") && s.len() == 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0047 decision 1: `sandbox.project.<id>` and `sandbox.kind.<kind>` set a level for one project or kind (quoted or not, an
    /// unknown value the strictest), which only raises the default; a line that names neither well is a problem whose level then
    /// holds for every agent.
    #[test]
    fn sandbox_lines_per_project_and_kind_only_raise_and_a_bad_one_holds_for_all() {
        use crate::sandbox::Level;
        let dir =
            std::env::temp_dir().join(format!("agora-test-sandbox-lines-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        std::fs::write(
            &file,
            "sandbox.kind.claude-code = worktree\nsandbox.project.github.com/Acme/App#0123456789abcdef0123456789abcdef01234567 = \"worktree-offline\"\nsandbox.kind.codex = off\n",
        )
        .unwrap();
        let p = read_policy(&file);
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.sandbox.level_for("other", "claude-code"), Level::Worktree);
        assert_eq!(p.sandbox.level_for("other", "codex"), Level::Off);
        assert_eq!(
            p.sandbox.level_for(
                "github.com/acme/app#0123456789abcdef0123456789abcdef01234567",
                "codex"
            ),
            Level::WorktreeOffline
        );
        assert!(p.sandbox.any_confined());
        // Over `sandbox = worktree`, an `off` line lowers nothing; a typo in a value is the strictest.
        std::fs::write(
            &file,
            "sandbox = worktree\nsandbox.kind.codex = off\nsandbox.kind.gemini = of\n",
        )
        .unwrap();
        let p = read_policy(&file);
        assert_eq!(p.sandbox.level_for("x", "codex"), Level::Worktree);
        assert_eq!(p.sandbox.level_for("x", "gemini"), Level::WorktreeOffline);
        // A line that names no project or a kind name with other characters: a problem, and its level holds for every agent.
        for bad in [
            "sandbox.project. = worktree",
            "sandbox.kind.Claude Code = worktree",
        ] {
            std::fs::write(&file, format!("{bad}\n")).unwrap();
            let p = read_policy(&file);
            assert_eq!(p.problems.len(), 1, "{bad}");
            assert_eq!(p.sandbox.level_for("x", "codex"), Level::Worktree, "{bad}");
            assert_eq!(
                p.skip_permissions,
                crate::launch_options::SkipPermissions::Forbid
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod process_record_tests {
    use super::super::workers::record_running;
    use super::record_new_processes;
    use agora_core::AgentId;
    use agora_protocol::v1::{self, event::Body};
    use std::collections::HashMap;

    fn identity(pid: u32) -> std::io::Result<agora_platform::ProcessIdentity> {
        Ok(agora_platform::ProcessIdentity {
            pid,
            group: pid,
            started: 1_700_000_000_000_000,
            boot: String::new(),
            name: "fake".into(),
        })
    }

    fn started(ledger: &crate::ledger::Ledger, run: u8, at: u64) {
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                run_id: vec![run; 16],
                ..Default::default()
            }),
            at,
        );
    }

    /// t-13637: a pid read before a person restarted the agent is neither written over the newer run's process nor remembered as
    /// written; the run's own is, and so is one in an entry that names no run.
    #[test]
    fn a_process_of_an_earlier_run_is_not_written_over_the_newer_runs() {
        let ledger = crate::ledger::Ledger::in_memory();
        let agent = AgentId::new("agent-1");
        let mut recorded = HashMap::new();
        let mut write = |pid: u32, run: Option<[u8; 16]>, at: u64| {
            let pids = [(agent.clone(), pid)];
            record_new_processes(
                &ledger,
                &mut recorded,
                &pids,
                &HashMap::new(),
                |_| run,
                identity,
                at,
            );
            (
                ledger.get("agent-1").unwrap().pid,
                recorded.get("agent-1").map(|p| p.pid),
            )
        };
        started(&ledger, 2, 1);
        assert_eq!(write(41, Some([1; 16]), 2), (0, None), "the earlier run's");
        assert_eq!(write(42, Some([2; 16]), 3), (42, Some(42)));
        assert_eq!(write(41, Some([1; 16]), 4).0, 42);
        // An entry that names no run, as an older version left it.
        ledger.forget_run_for_test("agent-1");
        assert_eq!(write(43, Some([3; 16]), 6), (43, Some(43)));
    }

    /// t-13637: what the loop saw of a terminal agent before a restart says nothing of the newer run: its holder, its level and how it was
    /// confined stay. The run's own look is written, also in an entry that names no run.
    #[test]
    fn a_look_at_a_terminal_agents_earlier_run_leaves_the_newer_runs_holder_and_confinement() {
        let ledger = crate::ledger::Ledger::in_memory();
        let look = |run: u8, level: &'static str| {
            let mut v = super::announce_tests::view("agent-1", true, true);
            v.run_id = Some([run; 16]);
            v.confinement = Some(level);
            v.held_confined = (level != "off").then_some((true, None));
            v
        };
        let held = |pid: u32| {
            let id = AgentId::new("agent-1");
            (vec![id.clone()], std::iter::once((id, (pid, 7))).collect())
        };
        let seen = || {
            let e = ledger.get("agent-1").unwrap();
            (
                e.holder_pid,
                e.confinement.unwrap_or_default(),
                e.confined_by,
            )
        };
        let by = agora_platform::CONFINED_BY.to_string();
        started(&ledger, 2, 1);
        record_running(&ledger, &look(2, "worktree"), &held(20), 2);
        let own = (20, "worktree".to_string(), by.clone());
        assert_eq!(seen(), own);
        record_running(&ledger, &look(1, "off"), &held(10), 3);
        assert_eq!(seen(), own, "the earlier run's look");
        ledger.forget_run_for_test("agent-1");
        record_running(&ledger, &look(3, "worktree"), &held(30), 4);
        assert_eq!(seen(), (30, "worktree".to_string(), by));
    }

    /// A pass that cannot name the holder of an agent that runs in one (its link just failed) leaves the entry's: the next node takes the
    /// agent up by it. One the node runs itself has none.
    #[test]
    fn a_pass_that_cannot_name_the_holder_leaves_the_name_in_the_entry() {
        let ledger = crate::ledger::Ledger::in_memory();
        let id = AgentId::new("agent-1");
        let mut v = super::announce_tests::view("agent-1", true, true);
        v.run_id = Some([1; 16]);
        started(&ledger, 1, 1);
        let holder = || {
            let e = ledger.get("agent-1").unwrap();
            (e.holder_pid, e.holder_started)
        };
        let named = (
            vec![id.clone()],
            std::iter::once((id.clone(), (20, 7))).collect(),
        );
        record_running(&ledger, &v, &named, 2);
        assert_eq!(holder(), (20, 7));
        record_running(&ledger, &v, &(vec![id], HashMap::new()), 3);
        assert_eq!(holder(), (20, 7), "held, its holder not known now");
        record_running(&ledger, &v, &(Vec::new(), HashMap::new()), 4);
        assert_eq!(holder(), (0, 0), "the node's own");
    }

    /// t-13860: what a start hands the ledger is what the supervision pass writes of the same agent: the pass then changes nothing in the
    /// entry and writes nothing, however the agent is confined. Whoever adds a field to one of the two finds it here.
    #[test]
    fn a_pass_after_a_start_finds_all_it_would_write() {
        let git: std::path::PathBuf = std::env::temp_dir().join("git-config").join("agent-0a");
        let job =
            crate::kept::KeptJobName::new("Local\\agora-keep-0123456789abcdef0123456789abcdef")
                .unwrap();
        for (level, held_confined, kept_job) in [
            ("off", None, None),
            ("worktree", Some((true, None)), None),
            ("worktree-offline", Some((false, Some(git.clone()))), None),
            ("worktree", Some((false, None)), Some(job)),
        ] {
            let dir =
                std::env::temp_dir().join(format!("agora-start-is-pass-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
            let file = dir
                .join(crate::ledger::LEDGER_DIR)
                .join(crate::ledger::LEDGER_FILE);
            let agent = AgentId::new("agent-1");
            let mut v = super::announce_tests::view("agent-1", true, true);
            v.run_id = Some([2; 16]);
            v.confinement = Some(level);
            v.confinement_next = "worktree";
            (v.held_confined, v.kept_job) = (held_confined, kept_job);
            // The ordinary login (empty) for one, a named account for the others.
            let account = if level == "off" {
                ""
            } else {
                "acct-0123456789abcdef"
            };
            v.account = Some(account.into());
            let start = crate::supervisor::HeldTerminalStart::of(
                v.clone(),
                [2; 16],
                identity(41).unwrap(),
                900,
                (20, 7),
            );
            ledger.held_at_start("agent-1", start);
            started(&ledger, 2, 2);
            let at_start = ledger.get("agent-1").unwrap();
            assert_eq!((at_start.pid, at_start.holder_pid), (41, 20));
            assert_eq!(at_start.confined_by.is_empty(), level == "off");
            assert_eq!(at_start.account.as_deref(), Some(account));
            // Any write makes the file again.
            std::fs::remove_file(&file).unwrap();
            let held = (
                vec![agent.clone()],
                std::iter::once((agent.clone(), (20, 7))).collect(),
            );
            record_running(&ledger, &v, &held, 3);
            record_new_processes(
                &ledger,
                &mut HashMap::new(),
                &[(agent.clone(), 41)],
                &[(agent, 900)].into(),
                |_| Some([2; 16]),
                identity,
                3,
            );
            assert_eq!(ledger.get("agent-1").unwrap(), at_start, "{level}");
            ledger.flush().unwrap();
            assert!(!file.exists(), "{level}: the pass wrote");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// t-15661 (ADR-0079 Amendments A and C): a full disk that refuses the second copy keeps the spawn's row, though the ledger holds
    /// the process in memory: a stop then and a damaged list would otherwise end the agent at the next start. Once a copy that names the
    /// process is written, the row goes.
    #[test]
    fn a_spawn_row_stays_until_a_written_copy_names_its_process() {
        let dir = std::env::temp_dir().join(format!("agora-procrec-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        let agent = AgentId::new("agent-1");
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.as_str().into(),
                ..Default::default()
            }),
            1,
        );
        ledger.flush().unwrap();
        // The disk refuses the copy from here (a folder in its place).
        let copy = dir
            .join(crate::ledger::LEDGER_DIR)
            .join(crate::ledger::LEDGER_COPY_FILE);
        let _ = std::fs::remove_file(&copy);
        std::fs::create_dir(&copy).unwrap();
        let pid = 4242;
        let pids = [(agent.clone(), pid)];
        let spawn = crate::spawn_record::SpawnRecord::in_memory();
        spawn.note(&agent, identity(pid).unwrap(), 2);
        let mut recorded = HashMap::new();
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            3,
        );
        assert_eq!(recorded.len(), 1, "the ledger holds the process in memory");
        spawn.settle(|a, p| ledger.copy_names(a, p), &pids, |_| true);
        let kept = spawn.rows_now();
        // The copy is written again: now the row goes.
        std::fs::remove_dir(&copy).unwrap();
        ledger.flush().unwrap();
        spawn.settle(|a, p| ledger.copy_names(a, p), &pids, |_| true);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.len(), 1, "kept while no written copy names it");
        assert!(spawn.is_empty());
    }

    #[test]
    fn the_spawn_tick_keeps_a_reused_pid_until_the_new_process_is_recorded() {
        let dir = std::env::temp_dir().join(format!("agora-procrec-reused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        let agent = AgentId::new("agent-1");
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.as_str().into(),
                ..Default::default()
            }),
            1,
        );
        let pid = 4242;
        let pids = [(agent.clone(), pid)];
        let mut recorded = HashMap::new();
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            2,
        );

        let mut replacement = identity(pid).unwrap();
        replacement.started += 1;
        let spawn = crate::spawn_record::SpawnRecord::in_memory();
        spawn.note(&agent, replacement.clone(), 3);
        spawn.settle(|a, p| ledger.copy_names(a, p), &pids, |_| true);
        let kept = spawn.rows_now();

        recorded.clear();
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            |_| Ok(replacement.clone()),
            4,
        );
        spawn.settle(|a, p| ledger.copy_names(a, p), &pids, |_| true);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].process, replacement);
        assert!(spawn.is_empty());
    }

    /// An agent in a scope of its own is, for a moment, still the scope's helper (`systemd-run`, which then runs the agent's program in
    /// place). Its identity is not recorded under the helper's name (the agent would look gone after a node restart): the next tick
    /// records the program's.
    #[test]
    fn the_scope_helper_is_never_recorded_as_the_agents_process() {
        if !agora_platform::is_scope_helper("systemd-run") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-procrec-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                kind: "fake".into(),
                ..Default::default()
            }),
            1,
        );
        let agent = AgentId::new("agent-1");
        let pids = vec![(agent.clone(), 4242)];
        let mut recorded = HashMap::new();
        let helper = |pid| {
            identity(pid).map(|mut i| {
                i.name = "systemd-run".into();
                i
            })
        };
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            helper,
            2,
        );
        assert!(recorded.is_empty() && ledger.get("agent-1").unwrap().process().is_none());
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            3,
        );
        assert_eq!(
            ledger.get("agent-1").unwrap().process().unwrap().name,
            "fake"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The supervisor starts a process before the node records `AgentStarted` (which makes the ledger entry). A tick in between must
    /// not remember the pid as written: the next tick has to write it once the entry exists.
    #[test]
    fn a_tick_before_the_agent_is_in_the_ledger_is_tried_again() {
        let dir = std::env::temp_dir().join(format!("agora-procrec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        let agent = AgentId::new("agent-1");
        let pids = vec![(agent.clone(), 4242)];
        let mut recorded = HashMap::new();

        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            2,
        );
        assert!(ledger.get("agent-1").is_none());
        assert!(
            recorded.is_empty(),
            "a pid the ledger did not take was remembered"
        );

        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                project_id: "p".into(),
                node_id: "n".into(),
                worktree_id: "w".into(),
                kind: "fake".into(),
                level: 2,
                ..Default::default()
            }),
            3,
        );
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            4,
        );
        assert_eq!(ledger.get("agent-1").unwrap().process().unwrap().pid, 4242);
        assert_eq!(recorded.get(agent.as_str()).map(|p| p.pid), Some(4242));

        // Written once: a later tick with the same pid reads nothing again.
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            |_| panic!("read again"),
            5,
        );
        // An agent that is gone is forgotten, so a new process of it is written.
        record_new_processes(
            &ledger,
            &mut recorded,
            &[],
            &HashMap::new(),
            |_| None,
            identity,
            6,
        );
        assert!(recorded.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #925: the time before a process was spawned is written with the process, in one ledger write, so a node that ends right after it
    /// leaves the bound for the node that takes the agent up from the holder, never a later time. A process whose start the node does
    /// not know is recorded with none, not with the time it was seen; the next node's take-up does not change it.
    #[test]
    fn a_processs_start_bound_is_written_with_the_process_and_outlives_the_node() {
        use super::{held_since, ms_after};
        use std::time::{Duration, UNIX_EPOCH};
        let dir = std::env::temp_dir().join(format!("agora-procsince-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let started = UNIX_EPOCH + Duration::from_nanos(1_700_000_000_123_400_001);
        assert_eq!(ms_after(started), 1_700_000_000_124);
        assert!(held_since(ms_after(started)).unwrap() >= started);
        assert_eq!(held_since(0), None);
        let (known, unknown) = (AgentId::new("agent-1"), AgentId::new("agent-2"));
        let pids = vec![(known.clone(), 4242), (unknown.clone(), 4343)];
        let starts: HashMap<AgentId, u64> = [(known.clone(), ms_after(started))].into();
        {
            let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
            for id in ["agent-1", "agent-2"] {
                ledger.observe(
                    &Body::AgentStarted(v1::AgentStarted {
                        agent_id: id.into(),
                        kind: "fake".into(),
                        level: 2,
                        ..Default::default()
                    }),
                    3,
                );
            }
            let mut recorded = HashMap::new();
            record_new_processes(
                &ledger,
                &mut recorded,
                &pids,
                &starts,
                |_| None,
                identity,
                1_700_000_000_500,
            );
            // The node ends here, right after the one write.
        }
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        let since = |id: &str| ledger.get(id).unwrap().process_since_ms;
        assert_eq!(since("agent-1"), 1_700_000_000_124);
        assert_eq!(
            since("agent-2"),
            0,
            "a time the process was only seen at was kept as its start"
        );
        // The next node takes the same processes up: what was recorded stays.
        let mut recorded = HashMap::new();
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            identity,
            1_700_000_009_000,
        );
        assert_eq!((since("agent-1"), since("agent-2")), (1_700_000_000_124, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A process that cannot be read yet (it is just starting) is tried again too.
    #[test]
    fn a_process_that_cannot_be_read_yet_is_tried_again() {
        let dir = std::env::temp_dir().join(format!("agora-procrec2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = crate::ledger::Ledger::open(&dir, 1).unwrap();
        let pids = vec![(AgentId::new("agent-1"), 7)];
        let mut recorded = HashMap::new();
        record_new_processes(
            &ledger,
            &mut recorded,
            &pids,
            &HashMap::new(),
            |_| None,
            |_| Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
            2,
        );
        assert!(recorded.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F870: an announcement re-states agents from a copy of the supervisor's list taken before the tick recorded their end or their
    /// restart. That stale copy must not change the ledger: a finished agent is not brought back (offered, and by policy resumed with a
    /// "carry on" message, after the node restarts), and a restarted one is not ended (its survivor recognised after a crash).
    #[test]
    fn a_stale_announcement_does_not_change_the_ledger() {
        use super::{Announce, EventSink};
        use crate::supervisor::{AgentView, SupervisorEvent};
        use agora_core::AgentState;
        let view = |running: bool, state: AgentState| AgentView {
            resumable_kind: false,
            launch_settings: Vec::new(),
            directory: false,
            terminal: true,
            level: agora_core::IntegrationLevel::L1Manifest,
            id: AgentId::new("agent-1"),
            kind: "fake".into(),
            state,
            reported: false,
            worktree: std::path::PathBuf::from("/wt/agent-1"),
            branch: "main".into(),
            project: "p".into(),
            running,
            wake_started: false,
            restarts: 0,
            run_id: None,
            parent: None,
            launch_options: Vec::new(),
            skips_permissions: false,
            resume_permission_reason: None,
            runs_inside: None,
            account: None,
            confinement: None,
            confinement_next: "off",
            held: false,
            held_confined: None,
            kept_job: None,
            unconfined_kept_job: None,
            picked: false,
            fork: None,
            moved: None,
            mesh_tools: true,
            host_restarted: false,
            blank: false,
        };
        let exited = |code| SupervisorEvent::Exited {
            agent: AgentId::new("agent-1"),
            status: agora_platform::ExitStatus {
                code: Some(code),
                signal: None,
            },
        };
        let started = SupervisorEvent::Started {
            agent: AgentId::new("agent-1"),
        };
        for restarted in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "agora-procrec-stale-{restarted}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let ledger = std::sync::Arc::new(crate::ledger::Ledger::open(&dir, 1).unwrap());
            let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
            sink.set_ledger(std::sync::Arc::clone(&ledger));
            let up = [view(true, AgentState::Working)];
            sink.supervisor_events(std::slice::from_ref(&started), &up);
            // The tick writes each new process the way it does in the node (#696).
            let mut recorded = HashMap::new();
            let pid = |p: u32| [(AgentId::new("agent-1"), p)];
            record_new_processes(
                &ledger,
                &mut recorded,
                &pid(4242),
                &HashMap::new(),
                |_| None,
                identity,
                2,
            );
            let copy = if restarted {
                // Crashed, restart pending: copied now; the tick then restarts it with a new process.
                let down = [view(false, AgentState::Unknown)];
                sink.supervisor_events(&[exited(1)], &down);
                record_new_processes(
                    &ledger,
                    &mut recorded,
                    &pid(5151),
                    &HashMap::new(),
                    |_| None,
                    identity,
                    3,
                );
                sink.supervisor_events(std::slice::from_ref(&started), &up);
                down.to_vec()
            } else {
                // Copied while it runs; the tick then records that it finished.
                let done = SupervisorEvent::StateChanged {
                    agent: AgentId::new("agent-1"),
                    state: AgentState::Done,
                    reported: false,
                };
                sink.supervisor_events(&[exited(0), done], &[view(false, AgentState::Done)]);
                up.to_vec()
            };
            sink.announce_present(&copy, &[], Announce::Present);
            ledger.flush().unwrap();
            drop((sink, ledger));
            let e = crate::ledger::Ledger::open(&dir, 10)
                .unwrap()
                .get("agent-1")
                .unwrap();
            if restarted {
                assert_eq!(e.process().map(|p| p.pid), Some(5151));
                assert!(
                    e.interrupted(),
                    "a restarted agent was ended by a stale copy"
                );
            } else {
                assert!(
                    !e.interrupted(),
                    "a finished agent was brought back by a stale copy"
                );
                assert_eq!(e.last_state, "done");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// t-13524 (F518835): an agent that crashed and waits for its restart is not written down as finished. The supervisor says Exited
    /// and Restarting in one tick; a node stopped, killed or cut off inside the restart's wait (1 s and more) must find it interrupted
    /// at its next start, offered to Resume and brought back by `resume = auto`. Ended it is only by a clean exit, by the node giving
    /// up (at once, or when a restart cannot even start), or by a stop.
    #[test]
    fn an_agent_waiting_for_its_restart_is_not_written_down_as_finished() {
        use super::EventSink;
        use crate::supervisor::{AgentView, SupervisorEvent};
        use agora_core::AgentState;
        let view = |running: bool, state: AgentState| AgentView {
            resumable_kind: false,
            launch_settings: Vec::new(),
            directory: false,
            terminal: true,
            level: agora_core::IntegrationLevel::L1Manifest,
            id: AgentId::new("agent-1"),
            kind: "fake".into(),
            state,
            reported: false,
            worktree: std::path::PathBuf::from("/wt/agent-1"),
            branch: "main".into(),
            project: "p".into(),
            running,
            wake_started: false,
            restarts: 0,
            run_id: None,
            parent: None,
            launch_options: Vec::new(),
            skips_permissions: false,
            resume_permission_reason: None,
            runs_inside: None,
            account: None,
            confinement: None,
            confinement_next: "off",
            held: false,
            held_confined: None,
            kept_job: None,
            unconfined_kept_job: None,
            picked: false,
            fork: None,
            moved: None,
            mesh_tools: true,
            blank: false,
            host_restarted: false,
        };
        let id = || AgentId::new("agent-1");
        let exited = |code| SupervisorEvent::Exited {
            agent: id(),
            status: agora_platform::ExitStatus {
                code: Some(code),
                signal: None,
            },
        };
        let restarting = || SupervisorEvent::Restarting {
            agent: id(),
            attempt: 1,
            after: std::time::Duration::from_secs(1),
        };
        let gave_up = |exit_code| SupervisorEvent::GaveUp {
            agent: id(),
            exit_code,
        };
        let done = SupervisorEvent::StateChanged {
            agent: id(),
            state: AgentState::Done,
            reported: false,
        };
        let stopped = || SupervisorEvent::Stopped {
            agent: id(),
            already_ended: true,
        };
        let down = [view(false, AgentState::Unknown)];
        // (what the ticks said after its start, whether it is to be offered at the next start)
        let cases: [(&str, Vec<Vec<SupervisorEvent>>, bool); 5] = [
            (
                "crashed, restart pending",
                vec![vec![exited(1), restarting()]],
                true,
            ),
            (
                "crashed and given up at once",
                vec![vec![exited(1), gave_up(Some(1))]],
                false,
            ),
            (
                "crashed, then its restart could not start and the node gave up",
                vec![vec![exited(1), restarting()], vec![gave_up(None)]],
                false,
            ),
            (
                "ended by itself with 0",
                vec![vec![exited(0), done.clone()]],
                false,
            ),
            (
                "crashed, then stopped by a person while its restart waited",
                vec![vec![exited(1), restarting()], vec![stopped()]],
                false,
            ),
        ];
        for (what, ticks, offered) in cases {
            let dir = std::env::temp_dir().join(format!(
                "agora-crash-wait-{}-{}",
                what.len(),
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let ledger = std::sync::Arc::new(crate::ledger::Ledger::open(&dir, 1).unwrap());
            let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
            sink.set_ledger(std::sync::Arc::clone(&ledger));
            sink.supervisor_events(
                &[SupervisorEvent::Started { agent: id() }],
                &[view(true, AgentState::Working)],
            );
            let mut recorded = HashMap::new();
            record_new_processes(
                &ledger,
                &mut recorded,
                &[(id(), 4242)],
                &HashMap::new(),
                |_| None,
                identity,
                2,
            );
            for tick in &ticks {
                sink.supervisor_events(tick, &down);
            }
            // The node is killed here, inside the restart's wait: what the next start reads is the file as it lies (no flush of
            // ours; the ledger must have written what it learned by itself).
            drop((sink, ledger));
            let e = crate::ledger::Ledger::open(&dir, 10)
                .unwrap()
                .get("agent-1")
                .unwrap();
            assert_eq!(
                e.interrupted(),
                offered,
                "{what}: interrupted {}",
                e.interrupted()
            );
            assert_eq!(
                e.ended, !offered,
                "{what}: ended {} end {:?}",
                e.ended, e.end
            );
            if offered {
                assert_eq!(
                    e.process().map(|p| p.pid),
                    None,
                    "{what}: its old process is not taken for a live one"
                );
            } else if what.contains("stopped") {
                assert_eq!(e.end, crate::ledger::END_REQUEST, "{what}");
            } else {
                assert_eq!(e.end, crate::ledger::END_SELF, "{what}");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// #1147 (audit of #1157): the agent's own words an event carries reach the hub with the node's secret values replaced.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod event_redaction_tests {
    use super::EventSink;
    use agora_protocol::v1::{self, event::Body};
    use std::sync::Arc;

    #[test]
    fn the_agents_words_in_an_event_hold_no_piece_of_a_secret() {
        let value = "SK-EVENT-0123456789-ABCDEFGHIJ";
        let dir = std::env::temp_dir().join(format!("agora-ev-redact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::credentials::SecretStore::in_data(&dir)
            .set("T", &crate::credentials::Secret::new(value).unwrap())
            .unwrap();
        let store = Arc::new(crate::transcript::Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(crate::credentials::SecretStore::in_data(&dir)),
        ));
        let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
        sink.set_secrets(store);
        let opt = |s: &str| v1::SessionOption {
            id: "plan".into(),
            name: format!("name {s}"),
            description: format!("{s} more"),
            skips_permissions: false,
        };
        // Whole, and cut at a text's end (the first 12 bytes of the value only).
        for s in [value, &value[..12]] {
            sink.record_bodies(vec![
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m1".into(),
                    from_agent_id: "a".into(),
                    to: "b".into(),
                    body: format!("use {s}"),
                }),
                Body::TaskChanged(v1::TaskChanged {
                    task_id: "t1".into(),
                    title: format!("{s} title"),
                    ..Default::default()
                }),
                Body::HandoffCreated(v1::HandoffCreated {
                    summary: format!("x {s}"),
                    refs: vec![format!("src/{s}")],
                    ..Default::default()
                }),
                Body::AgentSessionOptions(v1::AgentSessionOptions {
                    agent_id: "a".into(),
                    modes: vec![opt(s)],
                    models: vec![opt(s)],
                    current_mode: "plan".into(),
                    current_model: "plan".into(),
                }),
                Body::AgentSessionConfig(v1::AgentSessionConfig {
                    agent_id: "a".into(),
                    options: vec![v1::SessionConfigOption {
                        id: "o".into(),
                        name: format!("name {s}"),
                        description: format!("{s} d"),
                        choices: vec![opt(s)],
                        ..Default::default()
                    }],
                }),
                Body::AgentCommands(v1::AgentCommands {
                    agent_id: "a".into(),
                    commands: vec![v1::AgentCommand {
                        name: "c".into(),
                        description: format!("does {s}"),
                        input_hint: format!("{s} hint"),
                    }],
                }),
            ]);
        }
        let events = sink.events_after(0);
        assert!(events.len() >= 12);
        // Only the bodies carry the agent's words: the envelope's time and sequence are digits that can hold a piece of the
        // value by chance (`at_ms` ending in 2345 failed this test once).
        let bodies: Vec<_> = events.iter().map(|e| &e.body).collect();
        let text = format!("{bodies:?}");
        for i in 0..=value.len() - 4 {
            assert!(
                !text.contains(&value[i..i + 4]),
                "{:?} in {text}",
                &value[i..i + 4]
            );
        }
        // Ids are answered back: kept as they are.
        assert!(text.contains("\"plan\""));
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// G011 (t-580): the folder an agent asked a helper to start in is its own words too: when the node refuses the start before asking
    /// anyone, the `AgentStartRefused` event carries it with the node's secret values replaced, as the start card already does.
    #[test]
    fn a_refused_starts_folder_holds_no_secret() {
        let value = "SK-REFUSED-0123456789-ABCDEFGH";
        let dir = std::env::temp_dir().join(format!("agora-ev-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::credentials::SecretStore::in_data(&dir)
            .set("T", &crate::credentials::Secret::new(value).unwrap())
            .unwrap();
        let store = Arc::new(crate::transcript::Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(crate::credentials::SecretStore::in_data(&dir)),
        ));
        let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
        sink.set_secrets(store);
        sink.agent_start_refused(
            &agora_core::AgentId::new("a"),
            "k",
            &format!("/tmp/{value}/x"),
            "mesh.folder_not_allowed",
            "",
        );
        let text = format!(
            "{:?}",
            sink.events_after(0)
                .iter()
                .map(|e| &e.body)
                .collect::<Vec<_>>()
        );
        assert!(text.contains("AgentStartRefused"), "{text}");
        assert!(!text.contains(value), "{text}");
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// G023 (t-580): the note an agent writes in a preview suggestion is its own words too: the
    /// `PreviewSuggested` event carries it with the node's secret values replaced, as the start
    /// card's folder already does.
    #[test]
    fn a_preview_suggestions_note_holds_no_secret() {
        let value = "SK-SUGGESTED-0123456789-ABCDEFGH";
        let dir = std::env::temp_dir().join(format!("agora-ev-suggested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::credentials::SecretStore::in_data(&dir)
            .set("T", &crate::credentials::Secret::new(value).unwrap())
            .unwrap();
        let store = Arc::new(crate::transcript::Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(crate::credentials::SecretStore::in_data(&dir)),
        ));
        let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
        sink.set_secrets(store);
        sink.preview_suggested("a", 3000, &format!("app on 3000, key {value}"));
        let text = format!(
            "{:?}",
            sink.events_after(0)
                .iter()
                .map(|e| &e.body)
                .collect::<Vec<_>>()
        );
        assert!(text.contains("PreviewSuggested"), "{text}");
        assert!(!text.contains(value), "{text}");
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_local_board_card_reaches_the_log_with_a_bounded_redacted_title() {
        use agora_protocol::v1::{
            local_task_board_changed::Task, LocalTaskBoardChanged, LocalTaskBoardRow,
        };
        let value = "SK-LOCAL-BOARD-0123456789-ABCDEFGH";
        let dir = std::env::temp_dir().join(format!("agora-ev-local-task-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::credentials::SecretStore::in_data(&dir)
            .set(
                "TASK_TITLE",
                &crate::credentials::Secret::new(value).unwrap(),
            )
            .unwrap();
        let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
        sink.set_secrets(Arc::new(crate::transcript::Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(crate::credentials::SecretStore::in_data(&dir)),
        )));
        sink.record_local_board_bodies(vec![Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
            project_id: "p".into(),
            revision: 1,
            task: Some(Task::Upsert(LocalTaskBoardRow {
                fields: Some(agora_protocol::v1::TaskFields {
                    labels: vec![value.into(), "QA".into()],
                    release_reason: format!("Switching from {value}"),
                    released_by: "n1/a".into(),
                    ..Default::default()
                }),
                task_id: "t-1".into(),
                title: format!("{value} {}", "ç".repeat(512)),
                ..Default::default()
            })),
            ..Default::default()
        })])
        .unwrap();
        let events = sink.events_after(0);
        let Some(Body::LocalTaskBoardChanged(change)) = events[0].body.as_ref() else {
            panic!("expected local board event");
        };
        let Some(Task::Upsert(row)) = &change.task else {
            panic!("expected local board card");
        };
        assert_eq!(row.task_id, "t-1");
        assert!(row.title.len() <= agora_mesh::broker::Limits::default().max_title_bytes);
        assert!(!row.title.contains(value));
        let fields = row.fields.as_ref().unwrap();
        assert!(fields.labels.iter().all(|label| !label.contains(value)));
        assert!(fields.labels.iter().any(|label| label == "QA"));
        assert!(!fields.release_reason.contains(value));
        assert_eq!(fields.released_by, "n1/a");
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// G009 (t-580): an error the node answers the hub with holds no secret value of the node in its text parameters: an L3 adapter's
    /// `adapter.agent_exited` carries its agent's stderr tail, which may print the key the node gave the agent. Codes, numbers and
    /// other answers are left as they are.
    #[test]
    fn an_error_answer_reaches_the_hub_without_the_nodes_secret() {
        use agora_protocol::v1::{
            command_response, param_value, CommandResponse, ErrorInfo, ParamValue,
        };
        let value = "SK-ANSWER-0123456789-ABCDEFGH";
        let dir = std::env::temp_dir().join(format!("agora-ev-answer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::credentials::SecretStore::in_data(&dir)
            .set("T", &crate::credentials::Secret::new(value).unwrap())
            .unwrap();
        let store = Arc::new(crate::transcript::Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(crate::credentials::SecretStore::in_data(&dir)),
        ));
        let sink = EventSink::open(&dir.join("events"), "n1").unwrap();
        sink.set_secrets(store);
        let s = |v: &str| ParamValue {
            value: Some(param_value::Value::Str(v.into())),
        };
        let error = |tail: &str| CommandResponse {
            request_id: "r1".into(),
            result: Some(command_response::Result::Err(ErrorInfo {
                code: "adapter.agent_exited".into(),
                params: [
                    ("stage".to_string(), s("initialize")),
                    ("stderr_tail".to_string(), s(tail)),
                    (
                        "exit_code".to_string(),
                        ParamValue {
                            value: Some(param_value::Value::Int(1)),
                        },
                    ),
                ]
                .into_iter()
                .collect(),
            })),
        };
        let out = sink.answer_for_hub(error(&format!("error: invalid API key {value}")));
        let Some(command_response::Result::Err(e)) = &out.result else {
            panic!("{out:?}")
        };
        let text = format!("{e:?}");
        assert!(!text.contains(value), "{text}");
        assert_eq!(e.code, "adapter.agent_exited");
        assert_eq!(e.params["stage"], s("initialize"));
        assert_eq!(
            e.params["exit_code"].value,
            Some(param_value::Value::Int(1))
        );
        // Nothing to replace: the answer as it was.
        assert_eq!(sink.answer_for_hub(error("plain")), error("plain"));
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f341_reported_clears_session_on_agent_started() {
        let mut r = super::Reported::default();
        r.note(&Body::AgentSessionReported(v1::AgentSessionReported {
            agent_id: "a1".into(),
            session_id: "sess-old".into(),
        }));
        r.note(&Body::AgentExited(v1::AgentExited {
            agent_id: "a1".into(),
            exit_code: 0,
            ..Default::default()
        }));
        r.note(&Body::TerminalOpened(v1::TerminalOpened {
            terminal_id: "t1".into(),
            agent_id: "a1".into(),
            ..Default::default()
        }));
        assert_eq!(r.sessions.get("a1").map(String::as_str), Some("sess-old"));
        assert!(super::Reported::keeps(&Body::AgentStarted(
            v1::AgentStarted {
                agent_id: "a1".into(),
                ..Default::default()
            }
        )));
        r.note(&Body::AgentStarted(v1::AgentStarted {
            agent_id: "a1".into(),
            ..Default::default()
        }));
        assert!(
            !r.sessions.contains_key("a1"),
            "stale session kept after AgentStarted"
        );
        assert!(
            !r.exits.contains_key("a1"),
            "stale exit kept after AgentStarted"
        );
        assert!(
            !r.terminals.contains("a1"),
            "stale terminal kept after AgentStarted"
        );
    }

    #[test]
    fn f342_reported_clears_workspace_on_worktree_removed() {
        let mut r = super::Reported::default();
        r.note(&Body::WorkspaceRegistered(v1::WorkspaceRegistered {
            workspace_id: "directory:/tmp/p1".into(),
            node_id: "n1".into(),
            path: "/tmp/p1".into(),
            project_id: "p1".into(),
            ..Default::default()
        }));
        r.note(&Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
            agent_id: "a1".into(),
            workspace_id: "directory:/tmp/p1".into(),
        }));
        // As the clean-up says it: the folder's path, not the workspace id.
        assert!(super::Reported::keeps(&Body::WorktreeRemoved(
            v1::WorktreeRemoved {
                worktree_id: "/tmp/p1".into(),
            }
        )));
        r.note(&Body::WorktreeRemoved(v1::WorktreeRemoved {
            worktree_id: "/tmp/p1".into(),
        }));
        assert!(
            !r.workspaces.contains_key("directory:/tmp/p1"),
            "removed workspace still in Reported::workspaces"
        );
        assert!(
            !r.bound.contains_key("a1"),
            "removed workspace still in Reported::bound"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // unwrap and expect are allowed in tests
mod inside_tests {
    use super::inside;

    /// ADR-0158 (and T80): a peer speaks as an agent only when it is the agent's process or one below it, found by climbing from the
    /// peer; an agent with no process here admits any; a peer that cannot be read never does.
    #[test]
    fn only_the_agents_own_process_or_one_below_it_is_inside() {
        let me = std::process::id();
        assert!(inside(Some(me), Some(me)), "the agent's own process");
        assert!(inside(None, Some(me)), "no process of its own here: any");
        assert!(inside(None, None));
        assert!(!inside(Some(me), None), "a peer that cannot be read");
        // A child this process started (no `cfg(target_os)` outside agora-platform: the test needs a platform that reads parents,
        // which the first assertion above already proved).
        {
            let program = if cfg!(windows) { "cmd" } else { "sleep" };
            let args: &[&str] = if cfg!(windows) {
                &["/c", "ping -n 30 127.0.0.1 > nul"]
            } else {
                &["30"]
            };
            let mut child = std::process::Command::new(program)
                .args(args)
                .spawn()
                .expect("a child");
            assert!(
                inside(Some(me), Some(child.id())),
                "a process this one started"
            );
            assert!(
                !inside(Some(child.id()), Some(me)),
                "its parent is not below it"
            );
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// ADR-0167 (review of t-5711 S3a): the notice look runs every second on every node. With `mesh.tell_idle` off (the default), no
/// standby binding or request and (Amendment A) nothing the machine's `mesh.wake_terminal` could wake, it never takes the supervisor's
/// lock, which the input path shares; a request makes it look.
#[allow(clippy::unwrap_used)]
mod standby_look_tests {
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    use crate::mesh_standby::{prepare, request_path, Request};
    use crate::supervisor::{NodeLimits, RestartPolicy, Supervisor, SupervisorConfig};
    use crate::terminal::TerminalOptions;

    #[test]
    fn with_the_notices_off_and_no_standby_use_the_look_takes_no_supervisor_lock() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-standby-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(
                &dir.join("m"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        let data = dir.join("data");
        prepare(&data).unwrap();
        mesh.notices().set_standby(true, Some(&data));
        // ADR-0167 Amendment A: the machine's line on (the policy's default): with no unread item addressed to a running agent and
        // no new run it asks the broker only.
        mesh.notices()
            .set_wake_terminal(crate::mesh_notice::WakeTerminal::Leader);
        let sup = Arc::new(Mutex::new(Supervisor::new(SupervisorConfig {
            node: agora_core::NodeId::new("n1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        })));
        let chat = Arc::new(crate::chat::ChatBoard::new());
        // One look on a thread of its own, while this thread holds the supervisor's lock: whether it finished in `wait`.
        let look_finishes = |wait: Duration| {
            let (tx, rx) = mpsc::channel();
            let (sup, mesh, chat) = (Arc::clone(&sup), Arc::clone(&mesh), Arc::clone(&chat));
            std::thread::spawn(move || {
                super::super::workers::look_for_notices(
                    &sup,
                    &mesh,
                    &chat,
                    &[],
                    &crate::ledger::Ledger::in_memory(),
                    &Default::default(),
                );
                let _ = tx.send(());
            });
            (rx.recv_timeout(wait).is_ok(), rx)
        };
        // The folder was just made: the first look reads it (the lock is free), then it settles.
        assert!(look_finishes(Duration::from_secs(5)).0);
        std::thread::sleep(Duration::from_millis(2100));
        assert!(look_finishes(Duration::from_secs(5)).0);

        let held = sup.lock().unwrap();
        assert!(
            look_finishes(Duration::from_secs(2)).0,
            "the look waited for the supervisor's lock with nothing to do"
        );
        agora_platform::write_private(
            &request_path(&data, "agent-1"),
            Request::On(1).line().as_bytes(),
        )
        .unwrap();
        let (finished, rx) = look_finishes(Duration::from_millis(500));
        assert!(!finished, "a request makes the look ask the supervisor");
        drop(held);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// t-6196 (#1274): a machine says the name its environment gives (whole, as the browser tests set it), else its host name now up to
/// its first dot, whatever its id; with neither it says its id.
#[test]
fn a_machine_says_its_host_name_now_beside_its_first_id() {
    use super::events::host_name;
    let sys = |h: &str| Some(h.to_string());
    assert_eq!(host_name(None, sys("new-name"), "old-name"), "new-name");
    assert_eq!(host_name(None, sys(" mac.lan\n"), "mac"), "mac");
    assert_eq!(host_name(None, sys("DESKTOP-1"), "pc"), "DESKTOP-1");
    assert_eq!(host_name(None, sys("."), "pc"), "pc");
    assert_eq!(host_name(None, None, "pc"), "pc");
    assert_eq!(
        host_name(sys("Build server"), sys("ci-7"), "pc"),
        "Build server"
    );
    assert_eq!(host_name(sys(" "), sys("ci-7"), "pc"), "ci-7");
}

/// ADR-0190 slice 6 (agent-249's read, F1): one run's unknown host event words are audited once each and at most
/// `HOST_WORDS_PER_RUN` of them, whatever a process inside the agent sends; another run, or the same word again, is judged apart.
#[test]
fn a_runs_unknown_host_event_words_are_audited_at_most_a_few() {
    let mut seen = std::collections::HashSet::new();
    let agent = AgentId::new("agent-1");
    let run = Some([1; 16]);
    let word = |w: &str| (agent.clone(), run, w.to_string());
    let admitted = (0..20)
        .filter(|i| super::admit_host_word(&mut seen, word(&format!("w{i}"))))
        .count();
    assert_eq!(admitted, super::HOST_WORDS_PER_RUN);
    assert!(
        !super::admit_host_word(&mut seen, word("w0")),
        "a word audited already"
    );
    // The agent's next run, and another agent, each have their own few.
    assert!(super::admit_host_word(
        &mut seen,
        (agent.clone(), Some([2; 16]), "w0".to_string())
    ));
    assert!(super::admit_host_word(
        &mut seen,
        (AgentId::new("agent-2"), run, "w0".to_string())
    ));
}

/// ADR-0200 layer 1 (t-12291): the node's taker of a permission hook's question: refused as the supervisor refuses it, answered at
/// once with `no_one` and no card while nobody could answer (D1: no hub link, a link that is down, no trusted device), with `cut` and
/// no card for a text too long to show whole (D2), and otherwise opened with its card; a report of an event marked `end`, or one
/// that moves the agent on from waiting, ends it.
#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod hook_ask_taker_tests {
    use super::*;
    use crate::approvals::{NodeApprovals, P256Verifier, Verifier};
    use crate::hook_ask::{AskDecision, AskEnd, CardEvents, HookAsks};
    use crate::mesh_server::{AskNot, MailAsk, PermissionAsk, StateReports};
    use serde_json::{json, Value};

    /// Verifies nothing, but keeps no list: "someone could answer".
    struct Trusting;

    impl Verifier for Trusting {
        fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
            false
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    const KIND: &str = "kind = \"asks\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 55\n\
        [process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n\
        [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nask_max_s = 120\n\
        tool = \"tool_name\"\ncall = \"tool_use_id\"\n\
        [[hooks.event]]\nname = \"PreToolUse\"\nstate = \"working\"\ncall = \"start\"\n\
        [[hooks.event]]\nname = \"PostToolUse\"\nstate = \"working\"\ncall = \"end\"\n\
        [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n\
        [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"end\"\n";

    #[test]
    fn a_question_reaches_the_window_only_while_someone_could_answer_it() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let root = std::env::temp_dir().join(format!("agora-daemon-ask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: NodeId::new("n1"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        sup.register(agora_adapters::Manifest::parse(KIND).unwrap());
        let a = sup
            .start(
                &crate::supervisor::StartRequest {
                    kind: "asks".into(),
                    checkout: repo.clone(),
                    worktree_root: root.join("wt"),
                    name: "first".into(),
                    base: None,
                },
                Instant::now(),
            )
            .unwrap();
        let token = sup.report_token(&a).unwrap();
        let binding = sup.ask_binding(&a).unwrap();
        let peer = sup.report_root(&a);
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let events = Arc::new(EventSink::open(&data, "n1").unwrap());
        let approvals = Arc::new(NodeApprovals::new("n1", Box::new(P256Verifier::new())));
        let asks = Arc::new(HookAsks::new(
            Arc::clone(&approvals),
            Arc::clone(&events) as Arc<dyn CardEvents>,
        ));
        let taker = HookReports {
            chat: Arc::new(crate::chat::ChatBoard::new()),
            data_dir: data.clone(),
            switch_audit: Arc::new(Mutex::new(())),
            supervisor: Arc::new(Mutex::new(sup)),
            events: Arc::clone(&events),
            mesh: std::sync::Weak::new(),
            host_words: Mutex::default(),
            refusals: Mutex::default(),
            open_urls: Arc::default(),
            approvals: Arc::clone(&approvals),
            asks: Arc::clone(&asks),
            host_asks: Arc::new(crate::host_ask::HostAsks::new(
                Arc::clone(&approvals),
                Arc::clone(&events) as Arc<dyn CardEvents>,
            )),
        };
        let ls = json!({"command": "ls"});
        let question = |binding: &str, input: &Value| {
            taker.ask_permission(
                &a,
                peer,
                &PermissionAsk {
                    token: &token,
                    seq: 1,
                    binding,
                    tool: "Bash",
                    input,
                    session: None,
                    held: Duration::ZERO,
                },
            )
        };
        let report = |state: &str, event: &str, seq: u64| {
            taker.report_mail(
                &a,
                peer,
                &crate::supervisor::HookReport {
                    token: &token,
                    state,
                    seq,
                    session: None,
                },
                &MailAsk {
                    event,
                    session_start: None,
                    stop_hook_active: false,
                    call: Default::default(),
                    arrived: Instant::now(),
                    within: Duration::from_secs(1),
                },
            )
        };
        // D1: no hub link set up, one that is down, and one that is up with no trusted device: nobody could answer.
        assert_eq!(events.hub_link(), HubLinkState::None);
        assert_eq!(
            question(&binding, &ls).err(),
            Some(AskNot::Ended(AskEnd::NoOne))
        );
        events.set_hub_link(HubLinkState::Down);
        assert_eq!(
            question(&binding, &ls).err(),
            Some(AskNot::Ended(AskEnd::NoOne))
        );
        events.set_hub_link(HubLinkState::Up);
        assert_eq!(
            question(&binding, &ls).err(),
            Some(AskNot::Ended(AskEnd::NoOne))
        );
        assert_eq!(approvals.pending_count(), 0, "no card was raised");
        approvals.set_verifier(Box::new(Trusting));
        // Refused as the supervisor refuses it, before anything else.
        assert_eq!(
            question("0123", &ls).err(),
            Some(AskNot::Refused("binding"))
        );
        // D2: a text too long to show whole raises no card.
        let long = json!({"command": "x".repeat(crate::approvals::MAX_AGENT_DETAIL_BYTES + 1)});
        assert_eq!(
            question(&binding, &long).err(),
            Some(AskNot::Ended(AskEnd::Cut))
        );
        assert_eq!(approvals.pending_count(), 0);
        // Opened: its card shows the command, and waits the kind's `ask_max_s`.
        report("blocked", "PermissionRequest", 2).unwrap();
        let ticket = question(&binding, &ls).unwrap();
        assert_eq!(ticket.wait, Duration::from_secs(120));
        let card = approvals.waiting().pop().unwrap();
        assert_eq!(
            (card.id.as_str(), card.action.as_str(), card.detail.as_str()),
            (ticket.approval_id.as_str(), "Bash", "ls")
        );
        assert!(taker.ask_pending(&ticket.approval_id));
        // A report of the event marked `end`, with no change of state, ends it.
        report("blocked", "Stop", 3).unwrap();
        assert_eq!(
            ticket.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Elsewhere))
        );
        assert!(
            !taker.ask_pending(&ticket.approval_id),
            "its card withdrawn"
        );
        // A report that moves the agent on from waiting ends the next one.
        let ticket = question(&binding, &ls).unwrap();
        report("working", "UserPromptSubmit", 4).unwrap();
        assert_eq!(
            ticket.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Elsewhere))
        );
        assert_eq!(asks.open_count(), 0);
        // ADR-0161 Amendment B: a report taken names its tool call; one refused (an old sequence, another token) names none.
        let call = |event: &str, id: &str, seq: u64, token: &str| {
            taker.report_mail(
                &a,
                peer,
                &crate::supervisor::HookReport {
                    token,
                    state: "working",
                    seq,
                    session: None,
                },
                &MailAsk {
                    event,
                    session_start: None,
                    stop_hook_active: false,
                    call: crate::tool_calls::Said {
                        tool: Some(id),
                        call: Some(id),
                    },
                    arrived: Instant::now(),
                    within: Duration::from_secs(1),
                },
            )
        };
        let tools = || {
            let later = Instant::now() + crate::tool_calls::SHOWN_AFTER;
            let sup = taker.supervisor.lock().unwrap();
            let lines = sup.tool_lines(later);
            lines.into_iter().map(|l| l.tool).collect::<Vec<_>>()
        };
        call("PreToolUse", "old", 4, &token).unwrap_err();
        call("PreToolUse", "foreign", 5, "nope").unwrap_err();
        assert!(tools().is_empty());
        call("PreToolUse", "inbox_wait", 5, &token).unwrap();
        assert_eq!(tools(), ["inbox_wait"]);
        call("PostToolUse", "inbox_wait", 6, &token).unwrap();
        assert!(tools().is_empty());
        drop(taker);
        let _ = std::fs::remove_dir_all(&root);
    }
    /// A device "signs" by prefixing `key` to the message.
    struct Keyed;

    impl Verifier for Keyed {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "phone" && signature.strip_prefix(b"key".as_slice()) == Some(message)
        }
    }

    /// Agent-249's M1 (a): "Allow for this session" on a version 3 host's card follows the node's `skip_permissions` policy where the
    /// card is raised (`host_ask_check` through the taker's `host_prompt`): a request listing `session` gets it under `allow` only;
    /// under `confined_only` and `forbid` (a terminal host's confinement is not known: fail closed) its card has Allow once and Deny.
    #[test]
    fn a_host_card_offers_the_session_only_while_the_policy_allows_it() {
        use crate::launch_options::SkipPermissions as S;
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let root =
            std::env::temp_dir().join(format!("agora-daemon-hostask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: NodeId::new("n1"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"host3\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 1\n\
                 [process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n",
            )
            .unwrap(),
        );
        let a = sup
            .start(
                &crate::supervisor::StartRequest {
                    kind: "host3".into(),
                    checkout: repo.clone(),
                    worktree_root: root.join("wt"),
                    name: "first".into(),
                    base: None,
                },
                Instant::now(),
            )
            .unwrap();
        sup.set_host_protocol_for_test(&a, Some(crate::host_probe::HOST_PROTOCOL_ANSWERS));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let events = Arc::new(EventSink::open(&data, "n1").unwrap());
        events.set_hub_link(HubLinkState::Up);
        let approvals = Arc::new(NodeApprovals::new("n1", Box::new(Keyed)));
        let supervisor = Arc::new(Mutex::new(sup));
        let host_asks = Arc::new(crate::host_ask::HostAsks::new(
            Arc::clone(&approvals),
            Arc::clone(&events) as Arc<dyn CardEvents>,
        ));
        let taker = HookReports {
            chat: Arc::new(crate::chat::ChatBoard::new()),
            data_dir: data.clone(),
            switch_audit: Arc::new(Mutex::new(())),
            supervisor: Arc::clone(&supervisor),
            events: Arc::clone(&events),
            mesh: std::sync::Weak::new(),
            host_words: Mutex::default(),
            refusals: Mutex::default(),
            open_urls: Arc::default(),
            approvals: Arc::clone(&approvals),
            asks: Arc::new(HookAsks::new(
                Arc::clone(&approvals),
                Arc::clone(&events) as Arc<dyn CardEvents>,
            )),
            host_asks: Arc::clone(&host_asks),
        };
        assert!(taker.host_answers(&a));
        for (n, (policy, offered)) in [
            (S::ConfinedOnly, false),
            (S::Forbid, false),
            (S::Allow, true),
        ]
        .into_iter()
        .enumerate()
        {
            supervisor.lock().unwrap().set_skip_permissions(policy);
            let request = json!({
                "id": format!("req-{n}"),
                "kind": "approval",
                "tool": "Bash",
                "input": {"command": "ls"},
                "scopes": ["once", "session"],
            });
            let held = taker.host_prompt(&a, "approval_request", &request);
            assert!(held.is_some(), "{policy:?}: a card");
            let card = approvals.waiting().pop().unwrap();
            assert_eq!(card.offer.always.is_some(), offered, "{policy:?}");
            assert_eq!(
                card.offer.scopes().is_empty(),
                !offered,
                "{policy:?}: {:?}",
                card.offer.scopes()
            );
            assert_eq!(approvals.pending_count(), 1, "the previous card withdrawn");
        }
        // ADR-0190 Amendment F: a new conversation withdraws the card of the one before; nothing is answered to it there.
        let pid = supervisor.lock().unwrap().report_root(&a);
        let token = "t".repeat(64);
        let switch = |session: &str, seq: u64| {
            let report = crate::supervisor::HookReport {
                token: &token,
                state: "idle",
                seq,
                session: Some(session),
            };
            taker.host_switched(&a, pid, &report)
        };
        assert_eq!(switch("sess_a", 1), Ok(false), "none held: no change");
        supervisor
            .lock()
            .unwrap()
            .report_session(&a, "sess_a")
            .unwrap();
        assert_eq!(switch("sess_a", 2), Ok(false), "the same one");
        assert_eq!(approvals.pending_count(), 1);
        assert_eq!(switch("sess_b", 3), Ok(true));
        assert_eq!(approvals.pending_count(), 0);
        assert_eq!(host_asks.open_count(), 0);
        assert_eq!(switch("sess_c", 3), Ok(false), "an older report");
        // t-13516: a refused report is logged once for its run and reason.
        for seq in 4..8 {
            let refused = taker.report(&a, pid, &token, "idle", seq, Some("sess_c"));
            assert_eq!(refused, Err("session"));
        }
        assert_eq!(
            taker.report(&a, pid, "wrong", "idle", 8, None),
            Err("token")
        );
        assert_eq!(taker.report(&a, pid, &token, "idle", 1, None), Err("stale"));
        let logged: std::collections::BTreeSet<String> = taker
            .refusals
            .lock()
            .unwrap()
            .iter()
            .map(|(_, _, reason)| reason.clone())
            .collect();
        assert_eq!(logged, ["session", "token"].map(String::from).into());
        assert_eq!(
            supervisor.lock().unwrap().session_of(&a).as_deref(),
            Some("sess_b")
        );
        drop(taker);
        let _ = supervisor.lock().unwrap().stop(&a);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod full_disk_tests {
    use super::*;

    /// t-13332 (F518310): what is recorded while the disk has no room reaches the log when there is room, in its order, with the time it
    /// happened and without a hole in the numbers. Before, each was dropped: an agent that ended meanwhile ran on for ever at the hub.
    #[test]
    fn what_happens_on_a_full_disk_is_logged_when_there_is_room() {
        let dir = tempfile_dir("full-disk");
        let sink = EventSink::open(&dir, "n1").unwrap();
        let kinds = |sink: &EventSink| -> Vec<(u64, String)> {
            sink.events_after(0)
                .into_iter()
                .map(|e| {
                    let id = match e.body {
                        Some(Body::AgentExited(x)) => format!("ended {}", x.agent_id),
                        Some(Body::AgentStarted(x)) => format!("started {}", x.agent_id),
                        other => format!("{other:?}"),
                    };
                    (e.seq, id)
                })
                .collect()
        };
        let started = |id: &str| {
            sink.record(Body::AgentStarted(v1::AgentStarted {
                agent_id: id.into(),
                ..Default::default()
            }))
        };
        let ended = |id: &str| {
            sink.record(Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                ..Default::default()
            }))
        };
        started("a");
        sink.log.lock().unwrap().room = Some(0);
        ended("a");
        started("b");
        // The board's writer keeps its own changes and tries again, so it is told, and nothing of it waits twice.
        assert!(sink
            .record_local_board_bodies(vec![Body::AgentExited(v1::AgentExited::default())])
            .is_err());
        assert_eq!(kinds(&sink), [(1, "started a".to_string())]);
        // Room for two only: what waited goes first, and an agent's start that got in is noted although the event given now waits.
        sink.take_started();
        sink.log.lock().unwrap().room = Some(2);
        ended("b");
        assert_eq!(kinds(&sink).len(), 3);
        assert_eq!(
            sink.take_started()
                .into_iter()
                .map(|a| a.as_str().to_string())
                .collect::<Vec<_>>(),
            ["b"]
        );
        sink.log.lock().unwrap().room = None;
        // No event is needed for it: the tick writes what waits.
        sink.write_waiting();
        assert_eq!(sink.log.lock().unwrap().unwritten(), 0);
        assert_eq!(
            kinds(&sink),
            [
                (1, "started a".to_string()),
                (2, "ended a".to_string()),
                (3, "started b".to_string()),
                (4, "ended b".to_string()),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13332: only so much waits in memory; past it the oldest go, and once the rest is written the node says afresh what is true now,
    /// led by `NodeOnline`, so the hub never goes on from a hole it cannot see.
    #[test]
    fn past_the_bound_the_node_says_afresh_what_is_true() {
        let dir = tempfile_dir("full-bound");
        let sink = EventSink::open(&dir, "n1").unwrap();
        sink.set_announcer(Box::new(|sink, how| {
            assert!(matches!(how, Announce::Restart));
            sink.restate(Body::NodeOnline(v1::NodeOnline::default()));
        }));
        let note = |i: usize| {
            sink.record(Body::AgentExited(v1::AgentExited {
                agent_id: format!("{i}-{}", "x".repeat(1000)),
                ..Default::default()
            }))
        };
        sink.log.lock().unwrap().room = Some(0);
        let n = waiting::MAX_WAITING_BYTES / 1000 + 50;
        (0..n).for_each(note);
        sink.write_waiting();
        assert!(sink.events_after(0).is_empty());
        sink.log.lock().unwrap().room = None;
        sink.write_waiting();
        let events = sink.events_after(0);
        assert!(events.len() < n && events.len() > n / 2, "{}", events.len());
        assert!(events.iter().map(|e| e.seq).eq(1..=events.len() as u64));
        let newest = &events[events.len() - 2].body;
        assert!(
            matches!(newest, Some(Body::AgentExited(x)) if x.agent_id.starts_with(&format!("{}-", n - 1)))
        );
        assert!(matches!(
            events.last().unwrap().body,
            Some(Body::NodeOnline(_))
        ));
        assert_eq!(sink.last_online(), events.len() as u64);
        // Said once.
        sink.write_waiting();
        assert_eq!(sink.events_after(0).len(), events.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13332 (F518311): an acknowledgement that cannot be written (here a folder stands where its temporary goes) is no reason to end
    /// the hub link: the events stay, and a later one is written. Before, each ended it and the machine went offline every second.
    #[test]
    fn an_ack_that_cannot_be_kept_does_not_end_the_link() {
        let dir = tempfile_dir("full-ack");
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        for _ in 0..3 {
            sink.record(Body::AgentExited(v1::AgentExited::default()));
        }
        let up = crate::uplink::Uplink::new(Arc::clone(&sink), "test", &[]);
        std::fs::create_dir(dir.join("ack.tmp")).unwrap();
        up.on_ack(2);
        assert_eq!((sink.acked(), sink.events_after(0).len()), (0, 3));
        std::fs::remove_dir(dir.join("ack.tmp")).unwrap();
        up.on_ack(3);
        assert_eq!(sink.acked(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13496: while the disk takes its time with an acknowledgement (here a pipe nobody reads stands where its temporary goes), events
    /// are recorded and read, nothing counts as acknowledged, and a later, older one never replaces a newer. A node that ends before the
    /// write still has every event and sends only what the hub asks for.
    #[cfg(unix)]
    #[test]
    fn an_ack_the_disk_is_slow_with_holds_up_no_event() {
        let dir = tempfile_dir("slow-ack");
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let ended = || sink.record(Body::AgentExited(v1::AgentExited::default()));
        (0..3).for_each(|_| ended());
        let pipe = dir.join("ack.tmp");
        assert!(std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        let writing = {
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || sink.ack(3))
        };
        while sink.acking.try_lock().is_ok() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(!writing.is_finished(), "control: the disk is slow");
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || {
                sink.record(Body::AgentExited(v1::AgentExited::default()));
                let _ = tx.send(sink.events_after(0).len());
            });
        }
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(4));
        assert_eq!((sink.acked(), sink.oldest_retained()), (0, 1));
        // The node ends here: the next one has all four, and a hub that has three asks from the fourth on.
        {
            let next = Arc::new(EventSink::open(&dir, "n1").unwrap());
            assert_eq!((next.acked(), next.events_after(0).len()), (0, 4));
            assert_eq!(next.payloads_after_max(3, 64).unwrap().len(), 1);
        }
        // Linux cannot sync a pipe, so this one is not kept there; macOS can, and it is. The hub's next is kept on both.
        let _read = std::fs::File::open(&pipe).unwrap();
        writing.join().unwrap();
        let kept = if cfg!(target_os = "macos") { 3 } else { 0 };
        assert_eq!(sink.acked(), kept);
        let _ = std::fs::remove_file(&pipe);
        sink.ack(4);
        sink.ack(2);
        assert_eq!(sink.acked(), 4);
        assert_eq!(std::fs::read(dir.join("ack")).unwrap(), 4u64.to_le_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-ev-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// t-13332: an event the log never takes (too large) is dropped, as before: it does not wait, and nothing waits behind it.
    #[test]
    fn an_event_too_large_for_the_log_holds_nothing_up() {
        let dir = tempfile_dir("too-large");
        let sink = EventSink::open(&dir, "n1").unwrap();
        let ended = |id: String| {
            sink.record(Body::AgentExited(v1::AgentExited {
                agent_id: id,
                ..Default::default()
            }))
        };
        let large = "x".repeat(crate::event_buffer::MAX_PAYLOAD as usize + 1);
        ended(large.clone());
        assert_eq!(sink.log.lock().unwrap().unwritten(), 0);
        ended("a".into());
        // The same while there is no room: it goes when it is its turn, and those after it are written.
        sink.log.lock().unwrap().room = Some(0);
        ended("b".into());
        ended(large);
        ended("c".into());
        sink.log.lock().unwrap().room = None;
        sink.write_waiting();
        assert_eq!(sink.log.lock().unwrap().unwritten(), 0);
        let ids: Vec<String> = sink
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(Body::AgentExited(x)) => Some(x.agent_id),
                _ => None,
            })
            .collect();
        assert_eq!(ids, ["a", "b", "c"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod rest_tests {
    use super::super::*;

    /// t-13731: a rest lasts its time although something else woke the thread, and ends at once when the stop is set and the thread woken.
    #[test]
    fn a_rest_lasts_its_time_and_ends_with_the_stop() {
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::current().unpark();
        let from = Instant::now();
        assert!(!rest(Duration::from_millis(60), &stop));
        assert!(from.elapsed() >= Duration::from_millis(60));
        let resting = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || rest(Duration::from_secs(3600), &stop))
        };
        std::thread::sleep(Duration::from_millis(50));
        resting.thread().unpark();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!resting.is_finished(), "a wake without the stop");
        stop.store(true, Ordering::Release);
        resting.thread().unpark();
        assert!(resting.join().unwrap());
        // Told while it is at work, which also uses up the wake: it does not rest again.
        let stop = Arc::new(AtomicBool::new(false));
        let (told, tell) = std::sync::mpsc::channel::<()>();
        let working = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                tell.recv().unwrap();
                std::thread::park_timeout(Duration::ZERO);
                rest(Duration::from_secs(3600), &stop)
            })
        };
        stop.store(true, Ordering::Release);
        working.thread().unpark();
        told.send(()).unwrap();
        assert!(working.join().unwrap());
    }

    /// t-13731: a node that is dropped wakes every thread that rests; none is waited for until its next look (five seconds and more;
    /// a minute for the workspace clean-up, t-13895).
    #[test]
    fn a_node_that_stops_wakes_its_resting_threads() {
        // Every thread is in its first rest by then.
        a_dropped_node_is_gone_soon("rest", Duration::from_millis(500));
        // Right after its start: some threads are not at their first rest yet.
        a_dropped_node_is_gone_soon("rest0", Duration::ZERO);
    }

    /// t-13912: the Git watch sleeps the whole time between two rounds. An agent's start ends that sleep at once, and so does the stop.
    #[test]
    fn a_start_and_the_stop_wake_the_git_watch() {
        let root = std::env::temp_dir().join(format!("agora-gitwake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let sup = Mutex::new(Supervisor::new(SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: Default::default(),
            terminal: Default::default(),
            limits: Default::default(),
        }));
        let events = EventSink::open(&root.join("events"), "n").unwrap();
        let mesh =
            crate::mesh_server::MeshServer::new(&root.join("mesh"), Default::default()).unwrap();
        let (stop, wake) = (AtomicBool::new(false), crate::nudge::Nudge::default());
        std::thread::scope(|s| {
            let watch = s.spawn(|| {
                let asked = Default::default();
                watch_git(
                    &sup,
                    &events,
                    &mesh,
                    &stop,
                    &wake,
                    &asked,
                    Default::default(),
                    None,
                )
            });
            let asleep = || std::thread::sleep(Duration::from_millis(300));
            asleep();
            let from = Instant::now();
            wake.give();
            while wake.is_set() && from.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let start = from.elapsed();
            asleep();
            let from = Instant::now();
            stop.store(true, Ordering::Release);
            watch.thread().unpark();
            watch.join().unwrap();
            let ended = from.elapsed();
            // Without a wake each takes what is left of the five seconds between two rounds.
            let soon = Duration::from_secs(2);
            assert!(start < soon && ended < soon, "{start:?} {ended:?}");
        });
        drop(mesh);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-16080: the folders on a drive that needs more than half a second for every question get their counts too, beside a quick one.
    #[test]
    fn folders_on_a_slow_drive_are_counted_too() {
        use crate::folder_place::{Place, Places};
        use crate::supervisor::StartRequest;
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let root = std::env::temp_dir().join(format!("agora-drives-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: Default::default(),
            terminal: Default::default(),
            limits: Default::default(),
        });
        sup.set_places(Places::asking(
            "n",
            None,
            |_, _, _| Place::Another,
            |folder| {
                if folder.to_string_lossy().contains("-slow") {
                    std::thread::sleep(Duration::from_millis(700));
                }
                Ok("one".into())
            },
        ));
        let shell = if std::env::consts::OS == "windows" {
            "cmd.exe"
        } else {
            "sh"
        };
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"{shell}\"]\n"
            ))
            .unwrap(),
        );
        let folders = ["a-slow", "b-slow", "c-quick"].map(|n| root.join(n));
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
            let init = std::process::Command::new("git")
                .args(["init", "-q"])
                .arg(folder)
                .status();
            assert!(init.unwrap().success());
            std::fs::write(folder.join("new.txt"), "x\n").unwrap();
            sup.start_in_directory(
                &StartRequest {
                    kind: "shell".into(),
                    checkout: folder.clone(),
                    worktree_root: folder.clone(),
                    name: "s".into(),
                    base: None,
                },
                agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
                Instant::now(),
            )
            .unwrap();
        }
        let sup = Mutex::new(sup);
        let events = EventSink::open(&root.join("events"), "n").unwrap();
        let mesh =
            crate::mesh_server::MeshServer::new(&root.join("mesh"), Default::default()).unwrap();
        let (stop, wake) = (AtomicBool::new(false), crate::nudge::Nudge::default());
        let mut counted = std::collections::BTreeMap::new();
        std::thread::scope(|s| {
            let watch = s.spawn(|| {
                let asked = Default::default();
                watch_git(
                    &sup,
                    &events,
                    &mesh,
                    &stop,
                    &wake,
                    &asked,
                    Default::default(),
                    None,
                )
            });
            let end = Instant::now() + Duration::from_secs(60);
            while counted.len() < 3 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(100));
                for e in events.events_after(0) {
                    if let Some(Body::WorkspaceStatusChanged(c)) = e.body {
                        counted.insert(c.workspace_id, c.files_changed);
                    }
                }
            }
            stop.store(true, Ordering::Release);
            watch.thread().unpark();
            watch.join().unwrap();
        });
        drop(sup);
        drop(mesh);
        let _ = std::fs::remove_dir_all(&root);
        let all = folders.map(|f| (format!("directory:{}", f.to_string_lossy()), 1));
        assert_eq!(counted, all.into());
    }

    /// t-15678: a node that stops waits for a prompt being pasted, but only so long for one its agent does not read; that one is cut off.
    #[test]
    fn a_stop_waits_for_a_paste_and_cuts_off_one_that_hangs() {
        use crate::daemon::workers::PASTE_WAIT;
        let stop = |name: &str, paste_ends: Option<Duration>| {
            let root =
                std::env::temp_dir().join(format!("agora-paste-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("data")).unwrap();
            let node = Node::start(&NodeConfig {
                resume_all: false,
                node_id: "n".into(),
                socket: root.join("n.sock"),
                data_dir: root.join("data"),
                worktree_root: root.join("worktrees"),
                manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(
                    root.join("manifests"),
                ),
                projects: vec![],
                limits: Default::default(),
            })
            .unwrap();
            let mesh = Arc::clone(&node.mesh);
            let paste = mesh.dispatches().paste();
            let ended = paste_ends.map(|after| {
                let (mesh, paste) = (Arc::clone(&mesh), Arc::clone(&paste));
                std::thread::spawn(move || {
                    std::thread::sleep(after);
                    let cut = mesh.dispatches().pastes_cut_off();
                    drop(paste);
                    cut
                })
            });
            // The hanging one is held here, past the stop.
            let hangs = ended.is_none().then_some(paste);
            let began = Instant::now();
            drop(node);
            let took = began.elapsed();
            assert!(mesh.dispatches().pastes_cut_off());
            drop(hangs);
            let _ = std::fs::remove_dir_all(&root);
            (ended.map(|t| t.join().unwrap()), took)
        };
        let (cut, _) = stop("ends", Some(Duration::from_millis(200)));
        assert_eq!(cut, Some(false), "cut off before its Enter");
        let (_, took) = stop("hangs", None);
        assert!(
            took >= PASTE_WAIT && took < Duration::from_secs(10),
            "{took:?}"
        );
    }

    /// t-19518: after the ledger was lost, a start leaves everything kept under the name of an agent it does not list: that agent may run
    /// on in a keeper that did not answer. With a whole ledger, once the machine started again since the loss, or in a home that never had a
    /// ledger, the same files go; where such a home has a keeper that keeps agents, its ledger was lost.
    #[test]
    fn a_start_on_a_lost_ledger_takes_nothing_of_an_agent_it_does_not_know() {
        let left = |name: &str, lost: bool, earlier_boot: Option<String>| {
            let root =
                std::env::temp_dir().join(format!("agora-forgot-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let data = root.join("data");
            agora_platform::ensure_private_dir(&root).unwrap();
            agora_platform::ensure_private_dir(&data).unwrap();
            let plugin = root.join("codex/plugins/cache/agora-shared/shared-with-agents-agent-7");
            let sessions = data.join(crate::ledger::LEDGER_DIR);
            let files = [
                sessions.join("kept-agent-7.pb"),
                data.join("hooks/agent-7.json"),
                data.join("inboxes").join("5a".repeat(16)),
                data.join("transcripts/agent-7.prompts.json"),
                crate::attachments::folder(&data, "agent-7")
                    .unwrap()
                    .real_path()
                    .unwrap()
                    .join("a.png"),
                plugin.join("0123456789abcdef/x"),
            ];
            for f in &files {
                std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                std::fs::write(f, "{}").unwrap();
            }
            let shared = data.join(crate::shared_items::DIR);
            std::fs::create_dir_all(&shared).unwrap();
            let written = serde_json::to_string(&[&plugin]).unwrap();
            std::fs::write(shared.join("codex-plugins.json"), written).unwrap();
            if !name.starts_with("none") {
                // A whole one that lists nobody.
                drop(crate::ledger::Ledger::open(&data, 1).unwrap());
            }
            if let Some(agents) = name.strip_prefix("none-keeper-") {
                // The note a keeper writes of itself; this process stands in for it.
                let me = std::process::id();
                let started = agora_platform::process_start_time(me).unwrap();
                let note = crate::holder_note::info_path(&root, crate::holder_note::Place::First);
                agora_platform::ensure_private_dir(note.parent().unwrap()).unwrap();
                std::fs::write(note, format!("{me} {started} {agents}")).unwrap();
            }
            if lost {
                let _ = std::fs::remove_file(sessions.join(crate::ledger::LEDGER_COPY_FILE));
                std::fs::write(sessions.join(crate::ledger::LEDGER_FILE), b"{not json").unwrap();
            }
            if let Some(earlier) = earlier_boot {
                drop(crate::ledger::Ledger::open(&data, 1_800_000_000_000).unwrap());
                let file = sessions.join(crate::ledger::LEDGER_FILE);
                let mut v: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                v["lost_boot"] = earlier.into();
                std::fs::write(&file, v.to_string()).unwrap();
            }
            let node = Node::start(&NodeConfig {
                resume_all: false,
                node_id: "n".into(),
                socket: root.join("n.sock"),
                data_dir: data.clone(),
                worktree_root: root.join("worktrees"),
                manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(
                    root.join("manifests"),
                ),
                projects: vec![],
                limits: Default::default(),
            })
            .unwrap();
            let left = files.map(|f| f.exists());
            drop(node);
            let next = crate::ledger::Ledger::open(&data, 3).unwrap().next_id();
            assert_eq!(next == 1, !lost && name != "none-keeper-1", "{name} {next}");
            let _ = std::fs::remove_dir_all(&root);
            left
        };
        assert_eq!(left("whole", false, None), [false; 6], "control");
        assert_eq!(left("none", false, None), [false; 6], "a new home");
        assert_eq!(left("none-keeper-0", false, None), [false; 6], "still new");
        assert_eq!(left("none-keeper-1", false, None), [true; 6]);
        assert_eq!(left("lost", true, None), [true; 6]);
        if let Some(earlier) = crate::ledger::earlier_boot() {
            assert_eq!(left("lost-before", true, Some(earlier)), [false; 6]);
        }
    }

    fn a_dropped_node_is_gone_soon(tag: &str, after: Duration) {
        let root = std::env::temp_dir().join(format!("agora-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data")).unwrap();
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: "n".into(),
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(
                root.join("manifests"),
            ),
            projects: vec![],
            limits: Default::default(),
        })
        .unwrap();
        std::thread::sleep(after);
        let from = Instant::now();
        drop(node);
        let took = from.elapsed();
        let _ = std::fs::remove_dir_all(&root);
        assert!(took < Duration::from_millis(1500), "{took:?}");
    }
}

/// t-13820: a round of resumes that hangs in a folder is waited for its time, and for less once the node stops; one that ends is not waited
/// for any longer.
#[cfg(test)]
#[test]
fn a_round_that_hangs_is_waited_for_less_at_a_stop() {
    use super::workers::ended_within;
    let stop = AtomicBool::new(false);
    let (round, told) = std::sync::mpsc::channel::<()>();
    let began = Instant::now();
    assert!(!ended_within(&told, Duration::from_millis(300), &stop));
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::Release);
        });
        assert!(!ended_within(&told, Duration::from_secs(60), &stop));
    });
    let took = began.elapsed();
    assert!(
        took >= STOP_ROUND_WAIT && took < Duration::from_secs(30),
        "{took:?}"
    );
    drop(round);
    assert!(ended_within(&told, Duration::from_secs(60), &stop));
}

#[cfg(unix)]
thread_local! {
    static WAIT_FOR_HELD_EXIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WAIT_FOR_HELD_PIPE_EXIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static END_HELD_PIPE_CHILD: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(unix)]
pub(super) fn wait_for_held_pipe_exit(adapter: &mut agora_adapters::host::Adapter) {
    if WAIT_FOR_HELD_PIPE_EXIT.get() {
        END_HELD_PIPE_CHILD.with(|end| {
            if let Some(end) = end.borrow_mut().take() {
                end();
            }
        });
        let until = Instant::now() + Duration::from_secs(10);
        while adapter.exit_status(Duration::ZERO).is_none() {
            assert!(
                Instant::now() < until,
                "the pipe reader did not collect the fake holder's exit"
            );
            std::thread::yield_now();
        }
    }
}

#[cfg(unix)]
pub(super) fn wait_for_held_exit(terminal: &crate::terminal::TerminalHandle) {
    if WAIT_FOR_HELD_EXIT.get() {
        let until = Instant::now() + Duration::from_secs(10);
        let mut snapshot = terminal.snapshot();
        while snapshot.exit.is_none() {
            assert!(
                Instant::now() < until,
                "the terminal did not collect the fake holder's exit"
            );
            snapshot = terminal.wait_change(
                snapshot.seq,
                until.saturating_duration_since(Instant::now()),
            );
        }
    }
}
