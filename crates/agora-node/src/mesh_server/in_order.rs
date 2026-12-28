//! t-16256: the hub's commands about one project's team and flows, carried out here one after the other, in the order they came.
//!
//! Each write to the disk may stall, and a flow's stop names no version: a stop that got past the start sent after it would end the flow
//! just started, and a start that got past its stop would leave a stopped flow in force. One project's never wait for another's here.
//!
//! The threads are plain ones, so a node that ends does not wait for them. A write cut off there leaves the old `hub-teams.json` whole (a
//! file beside it, renamed over it), and what was not carried out comes again: the hub states the team and its flows at each new link.

use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};

type Job = Box<dyn FnOnce() + Send>;

/// The jobs that wait, by project; a project is in it exactly while a thread carries out its jobs.
type Waiting = Mutex<HashMap<String, VecDeque<Job>>>;

#[derive(Default)]
pub(crate) struct InOrder(Arc<Waiting>);

fn lock(waiting: &Waiting) -> MutexGuard<'_, HashMap<String, VecDeque<Job>>> {
    waiting.lock().unwrap_or_else(|e| e.into_inner())
}

impl InOrder {
    /// Runs `job` off the caller's thread, after every job given before for `project` (a folded id). Never waits for one.
    pub(crate) fn run(&self, project: &str, job: impl FnOnce() + Send + 'static) {
        {
            let mut waiting = lock(&self.0);
            if let Some(jobs) = waiting.get_mut(project) {
                jobs.push_back(Box::new(job));
                return;
            }
            waiting.insert(project.to_string(), VecDeque::from([Box::new(job) as Job]));
        }
        let (waiting, of) = (Arc::clone(&self.0), project.to_string());
        let started = std::thread::Builder::new()
            .name("agora-hub-team".into())
            .spawn(move || carry_out(&waiting, &of));
        if let Err(e) = started {
            // Not carried out and not answered, as any command no thread could be had for; the project's next one tries again.
            let left = lock(&self.0).remove(project);
            crate::log_line!(
                "hub-teams: project {project}: no thread for {} of the hub's commands ({e})",
                left.map_or(0, |jobs| jobs.len())
            );
        }
    }
}

/// Carries out the jobs of `project` until none waits. One that panics ends alone: those after it still run.
fn carry_out(waiting: &Waiting, project: &str) {
    loop {
        let next = {
            let mut waiting = lock(waiting);
            let next = waiting.get_mut(project).and_then(VecDeque::pop_front);
            if next.is_none() {
                // Under the same lock, so a job given from now on starts a thread of its own.
                waiting.remove(project);
            }
            next
        };
        let Some(job) = next else { return };
        let _ = catch_unwind(AssertUnwindSafe(job));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// One project's jobs run in the order given, past one that panics; another project's runs while the first is held; and once all are
    /// done nothing is kept of either, and the next job runs.
    #[test]
    fn one_projects_jobs_run_in_order_and_hold_up_no_other() {
        let order = InOrder::default();
        let (open, gate) = channel::<()>();
        let (said, heard) = channel();
        let say = |what: &'static str| {
            let said = said.clone();
            move || said.send(what).unwrap()
        };
        let first = say("first");
        order.run("p", move || {
            gate.recv().unwrap();
            first();
        });
        order.run("p", || panic!("one that panics"));
        order.run("p", say("third"));
        order.run("q", say("another project's"));
        assert_eq!(heard.recv().unwrap(), "another project's");
        open.send(()).unwrap();
        assert_eq!(heard.recv().unwrap(), "first");
        assert_eq!(heard.recv().unwrap(), "third");
        while !lock(&order.0).is_empty() {
            std::thread::yield_now();
        }
        order.run("p", say("later"));
        assert_eq!(heard.recv().unwrap(), "later");
    }
}
