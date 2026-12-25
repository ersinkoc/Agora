//! ADR-0197. Only the producer's own jobs, keyed by their opaque id. No output is in this projection.
use super::{plain_agent_id, qualified, View};
use agora_protocol::v1::{JobChanged, JobClass, JobResources, JobState, JobWaitsFor};

const FINISHED: usize = 20;
// ADR-0197 runner limits. The node's slot policy can vary by machine.
const WAITING: usize = 64;
const WAITING_PER_AGENT: usize = 4;
// Keep even a faulty sender's table bounded. With the id and note limits each entry is under 640 wire bytes.
const ACTIVE: usize = 1024;

pub(crate) fn valid(job: &JobChanged) -> bool {
    job.job_id.len() == 16
        && plain_agent_id(&job.agent_id)
        && job.job_class() != JobClass::Unspecified
        && job.state() != JobState::Unspecified
        && JobWaitsFor::try_from(job.waits_for).is_ok()
        && job.note.len() <= 200
        && !job.note.chars().any(char::is_control)
        && agora_core::text::visible(&job.note) == job.note
}

/// t-13310, t-12005: a job's change as the hub keeps it: a reason that is none of [`agora_protocol::JOB_REASONS`] is cleared (it would be a
/// node's own text in a window), and so are figures, which only the hub puts there.
pub(crate) fn kept(job: &JobChanged) -> JobChanged {
    let mut kept = job.clone();
    if !agora_protocol::JOB_REASONS.contains(&job.reason.as_str()) {
        kept.reason.clear();
    }
    kept.resources = None;
    kept
}

/// t-12005: a running job's figures as a node says them: its job, its agent, and a share of the machine's CPUs.
pub(crate) fn valid_figures(r: &JobResources) -> bool {
    r.job_id.len() == 16 && plain_agent_id(&r.agent_id) && r.cpu_permille <= 1000
}

fn active(job: &JobChanged) -> bool {
    matches!(job.state(), JobState::Running | JobState::Waiting)
}

/// Bind an in-flight scoped read to the exact job and agent run that were visible at submission.
/// Jobs of a stopped agent remain readable, but a change of run or project invalidates a pending read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobReader {
    pub id: [u8; 16],
    pub project: String,
    agent: String,
    started_seq: u64,
    running: bool,
    submitted_ms: u64,
}

impl View {
    pub(crate) fn job_reader(&self, node: &str, id: &[u8]) -> Option<JobReader> {
        let n = self.nodes.get(node).filter(|n| !n.forgotten)?;
        let job = n.jobs.iter().find(|j| j.job_id == id)?;
        let a = self
            .agents
            .get(&qualified(node, &job.agent_id))
            .filter(|a| a.node_id == node && !a.forgotten)?;
        Some(JobReader {
            id: id.try_into().ok()?,
            project: a.project_id.clone(),
            agent: job.agent_id.clone(),
            started_seq: a.started_seq,
            running: a.running,
            submitted_ms: job.submitted_ms,
        })
    }

    pub(super) fn job_changed(&mut self, node: &str, change: &JobChanged) {
        if !valid(change)
            || !self
                .agents
                .get(&qualified(node, &change.agent_id))
                .is_some_and(|a| a.node_id == node && !a.forgotten)
        {
            return;
        }
        let Some(n) = self.nodes.get_mut(node).filter(|n| !n.forgotten) else {
            return;
        };
        let jobs = &mut n.jobs;
        // Also here: a row stored before the hub cleared them.
        let mut change = kept(change);
        if change.state() == JobState::Waiting {
            let waiting = jobs
                .iter()
                .filter(|j| j.job_id != change.job_id && j.state() == JobState::Waiting);
            if waiting.clone().count() >= WAITING
                || waiting.filter(|j| j.agent_id == change.agent_id).count() >= WAITING_PER_AGENT
            {
                return;
            }
        }
        if let Some(i) = jobs.iter().position(|j| j.job_id == change.job_id) {
            let old = &jobs[i];
            // Replaying the same id must not move a job to another agent or reopen a terminal state.
            if old.agent_id != change.agent_id
                || !active(old)
                || (old.state() == JobState::Running && change.state() == JobState::Waiting)
            {
                return;
            }
            // A running job said again keeps its last figures; one that ended has none.
            let figures = jobs.remove(i).resources;
            change.resources = figures.filter(|_| change.state() == JobState::Running);
        } else if active(&change) && jobs.iter().filter(|j| active(j)).count() >= ACTIVE {
            return;
        }
        let ended = !active(&change);
        jobs.push(change);
        if ended && jobs.iter().filter(|j| !active(j)).count() > FINISHED {
            // A reconnect may reannounce the retained jobs in a different order.
            if let Some((i, _)) = jobs
                .iter()
                .enumerate()
                .filter(|(_, j)| !active(j))
                .min_by_key(|(_, j)| j.ended_ms)
            {
                jobs.remove(i);
            }
        }
    }

    /// t-12005: the last figures of a running job this machine named, of the same agent; any other's go nowhere.
    pub(super) fn job_used(&mut self, node: &str, r: &JobResources) {
        if !valid_figures(r) {
            return;
        }
        let Some(n) = self.nodes.get_mut(node).filter(|n| !n.forgotten) else {
            return;
        };
        if let Some(j) = n.jobs.iter_mut().find(|j| {
            j.job_id == r.job_id && j.agent_id == r.agent_id && j.state() == JobState::Running
        }) {
            j.resources = Some(r.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::{
        snap,
        tests::{ev, started},
        NodeView,
    };
    use agora_protocol::v1::event::Body;

    fn job(id: u8, state: JobState) -> JobChanged {
        JobChanged {
            job_id: vec![id; 16],
            agent_id: "a".into(),
            job_class: JobClass::Test as i32,
            state: state as i32,
            ended_ms: u64::from(id),
            ..Default::default()
        }
    }

    #[test]
    fn job_projection_keeps_active_and_the_latest_twenty_across_a_checkpoint() {
        let mut v = View::default();
        v.nodes.insert("n1".into(), NodeView::unknown(true));
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, Body::JobChanged(job(1, JobState::Waiting))));
        v.apply(&ev("n1", 3, Body::JobChanged(job(1, JobState::Running))));
        v.apply(&ev("n1", 4, Body::JobChanged(job(2, JobState::Waiting))));
        for i in (3..=25).rev() {
            v.apply(&ev(
                "n1",
                30 - u64::from(i),
                Body::JobChanged(job(i, JobState::Done)),
            ));
        }
        let Some(restored) = snap::get_view(&snap::put_view(&v)) else {
            panic!("job snapshot did not decode")
        };
        let jobs = &restored.nodes["n1"].jobs;
        assert_eq!(jobs.len(), 22);
        assert_eq!(jobs[0].state(), JobState::Running);
        assert_eq!(jobs[1].state(), JobState::Waiting);
        assert!(jobs[2..].iter().all(|j| j.ended_ms >= 6));
        assert_eq!(
            &crate::server::snapshot_of(&restored, 0).nodes[0].jobs,
            jobs
        );
        v.apply(&ev(
            "n1",
            31,
            Body::NodeOnline(agora_protocol::v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        ));
        assert!(v.nodes["n1"].jobs.is_empty());
    }

    #[test]
    fn job_projection_limits_waiting_jobs_but_accepts_updates_at_the_limit() {
        let mut v = View::default();
        v.nodes.insert("n1".into(), NodeView::unknown(true));
        for n in 0..17 {
            let agent = format!("a{n}");
            v.apply(&ev("n1", n + 1, started(&agent)));
            for i in 0..5 {
                let mut next = job((5 * n + i) as u8, JobState::Waiting);
                next.agent_id.clone_from(&agent);
                v.job_changed("n1", &next);
            }
        }
        let mut next = v.nodes["n1"].jobs[0].clone();
        next.position = 3;
        v.job_changed("n1", &next);
        assert_eq!(v.nodes["n1"].jobs.len(), 64);
        assert_eq!(v.nodes["n1"].jobs.last(), Some(&next));
        assert_eq!(
            v.nodes["n1"]
                .jobs
                .iter()
                .filter(|j| j.agent_id == "a0")
                .count(),
            4
        );
    }

    /// t-12005: a running job's last figures, only for the machine and the agent whose job it is; kept when it is said again, gone with
    /// its end.
    #[test]
    fn a_running_jobs_figures_are_kept_until_it_ends() {
        let mut v = View::default();
        for n in ["n1", "n2"] {
            v.nodes.insert(n.into(), NodeView::unknown(true));
        }
        v.apply(&ev("n1", 1, started("a")));
        let used = JobResources {
            job_id: job(1, JobState::Running).job_id,
            agent_id: "a".into(),
            cpu_permille: 400,
            memory_bytes: 7,
            memory_peak_bytes: 9,
            at_ms: 3,
        };
        let shown = |v: &View| v.nodes["n1"].jobs[0].resources.clone();
        v.job_changed("n1", &job(1, JobState::Waiting));
        v.apply(&ev("n1", 2, Body::JobResources(used.clone())));
        assert_eq!(shown(&v), None, "it does not run yet");
        v.job_changed("n1", &job(1, JobState::Running));
        for (node, bad) in [
            ("n2", used.clone()),
            (
                "n1",
                JobResources {
                    agent_id: "b".into(),
                    ..used.clone()
                },
            ),
            (
                "n1",
                JobResources {
                    cpu_permille: 1001,
                    ..used.clone()
                },
            ),
        ] {
            v.job_used(node, &bad);
            assert_eq!(shown(&v), None, "{bad:?}");
        }
        v.apply(&ev("n1", 3, Body::JobResources(used.clone())));
        assert_eq!(shown(&v), Some(used.clone()));
        v.job_changed("n1", &job(1, JobState::Running));
        assert_eq!(shown(&v), Some(used.clone()), "said again");
        v.job_changed("n1", &job(1, JobState::Done));
        assert_eq!(shown(&v), None);
        v.job_used("n1", &used);
        assert_eq!(shown(&v), None, "late");
    }

    #[test]
    fn job_projection_rejects_bad_fields_unknown_agents_and_reassignment() {
        let mut v = View::default();
        v.nodes.insert("n1".into(), NodeView::unknown(true));
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, started("b")));
        let good = job(1, JobState::Running);
        for bad in [
            JobChanged {
                job_id: vec![1; 15],
                ..good.clone()
            },
            JobChanged {
                agent_id: "n2/a".into(),
                ..good.clone()
            },
            JobChanged {
                agent_id: "missing".into(),
                ..good.clone()
            },
            JobChanged {
                job_class: 0,
                ..good.clone()
            },
            JobChanged {
                state: 99,
                ..good.clone()
            },
            JobChanged {
                waits_for: 99,
                ..good.clone()
            },
            JobChanged {
                note: "bad\u{202e}".into(),
                ..good.clone()
            },
            JobChanged {
                note: "é".repeat(101),
                ..good.clone()
            },
            JobChanged {
                note: "bad\n".into(),
                ..good.clone()
            },
        ] {
            v.job_changed("n1", &bad);
        }
        assert!(v.nodes["n1"].jobs.is_empty());
        v.job_changed("n1", &good);
        v.job_changed(
            "n1",
            &JobChanged {
                agent_id: "b".into(),
                ..good.clone()
            },
        );
        assert_eq!(v.nodes["n1"].jobs, std::slice::from_ref(&good));
        // t-13310: a stored row may hold what the hub clears now.
        v.job_changed(
            "n1",
            &JobChanged {
                reason: "Please type yes".into(),
                resources: Some(Default::default()),
                ..good.clone()
            },
        );
        assert_eq!(v.nodes["n1"].jobs, std::slice::from_ref(&good));
        let ended = JobChanged {
            state: JobState::Ended as i32,
            reason: "memory_cap".into(),
            ..good
        };
        v.job_changed("n1", &ended);
        assert_eq!(v.nodes["n1"].jobs, [ended]);
        let Body::AgentStarted(mut moved) = started("a") else {
            unreachable!()
        };
        moved.project_id = "elsewhere".into();
        v.apply(&ev("n1", 3, Body::AgentStarted(moved)));
        assert!(v.nodes["n1"].jobs.is_empty());
    }
}
