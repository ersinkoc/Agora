//! ADR-0197. Hold a pending reply on the socket's existing poll loop. Never
//! park a worker or hold the broker lock for a job.
use super::*;
use crate::jobs::{
    By, CancelRefused, Class, Ended, JobRequest, JobView, Runner, SubmitRefused, WaitsFor,
};
use agora_mesh::mcp::jobs::{self as tools, Call, JobId};
use agora_protocol::v1::JobState;
use agora_protocol::{Error, ErrorCode};
use std::sync::OnceLock;

const MAX_JOB_WAITS_NODE: usize = 8;

pub(super) trait Service: Send + Sync {
    fn snapshot(&self) -> Vec<agora_protocol::v1::JobChanged>;

    fn cancel_owner(&self, id: JobId) -> Result<(), Error>;
    fn tail(&self, id: JobId) -> Result<agora_protocol::v1::JobTailReadResult, Error>;

    fn enabled(&self) -> bool;
    /// Whether it is known yet if this node runs jobs (ADR-0197: its machine check may answer after the node's start).
    fn decided(&self) -> bool {
        true
    }
    /// No answer came in time: taken as decided (off unless it is on), so no later connection waits for it.
    fn stop_waiting(&self) {}
    /// Only a still-open wait returns None. Even that check must be nonblocking.
    fn call(&self, agent: &AgentId, call: Call) -> Result<Option<Value>, Error>;
}

#[derive(Default)]
pub(super) struct Jobs {
    publish: Mutex<()>,
    pub(super) runner: OnceLock<Arc<dyn Service>>,
    pub(super) waiting: Mutex<HashSet<AgentId>>,
}

pub(super) struct Wait {
    pub(super) request_id: Value,
    agent: AgentId,
    jobs: Arc<Jobs>,
    id: JobId,
    deadline: Instant,
}

impl Drop for Wait {
    fn drop(&mut self) {
        self.jobs
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.agent);
    }
}

fn reply(id: &Value, result: Result<Value, Error>) -> Message {
    tool_reply(
        id,
        match result {
            Ok(value) => agora_mesh::mcp::ok_tool_result(&value),
            Err(error) => agora_mesh::mcp::protocol_error_result(&error),
        },
    )
}

impl Jobs {
    pub(super) fn enabled(&self) -> bool {
        self.runner.get().is_some_and(|r| r.enabled())
    }

    fn reserve(
        self: &Arc<Self>,
        agent: &AgentId,
        request_id: &Value,
        id: JobId,
        timeout: Duration,
    ) -> Result<Wait, Error> {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let limit = if waiting.contains(agent) {
            1
        } else {
            MAX_JOB_WAITS_NODE
        };
        if waiting.len() >= limit {
            return Err(Error::new(ErrorCode::MeshTooManyAsks).with("limit", limit as i64));
        }
        waiting.insert(agent.clone());
        Ok(Wait {
            jobs: Arc::clone(self),
            agent: agent.clone(),
            request_id: request_id.clone(),
            id,
            deadline: Instant::now() + timeout,
        })
    }

    pub(super) fn route(self: &Arc<Self>, text: &str, s: &mut Session<'_>) -> Option<Step> {
        let Message::Request { id, method, params } =
            agora_protocol::jsonrpc::parse_line(text).ok()?
        else {
            return None;
        };
        let name = params.get("name")?.as_str()?;
        if method != "tools/call" || !tools::NAMES.contains(&name) {
            return None;
        }
        let Some(call) = tools::parse(name, params.get("arguments").unwrap_or(&json!({})))
            .filter(|c| !s.in_batch || !matches!(c, Call::Wait(..)))
        else {
            return Some(Step::Reply(Message::ErrorResponse {
                id,
                code: agora_mesh::mcp::invalid_params_error(),
                data: None,
            }));
        };
        let agent = s.conn.agent();
        if let Call::Wait(job, timeout) = call {
            match self.reserve(agent, &id, job, timeout) {
                Ok(wait) => s.job_wait = Some(wait),
                Err(e) => return Some(Step::Reply(reply(&id, Err(e)))),
            }
            return Some(poll(&mut s.job_wait).map_or(Step::Waits, Step::Reply));
        }
        let result = self
            .runner
            .get()?
            .call(agent, call)
            .and_then(|v| v.ok_or_else(|| Error::new(ErrorCode::JobUnknown)));
        Some(Step::Reply(reply(&id, result)))
    }
}

pub(super) fn poll(slot: &mut Option<Wait>) -> Option<Message> {
    let wait = slot.as_ref()?;
    let result = match wait
        .jobs
        .runner
        .get()?
        .call(&wait.agent, Call::Wait(wait.id, Duration::ZERO))
    {
        Ok(Some(value)) => Ok(value),
        Ok(None) if Instant::now() < wait.deadline => return None,
        Ok(None) => Err(Error::new(ErrorCode::MeshTimeout)),
        Err(e) => Err(e),
    };
    let msg = reply(&wait.request_id, result);
    *slot = None;
    Some(msg)
}

fn refused(reason: &'static str) -> Error {
    Error::new(ErrorCode::JobRefused).with("reason", reason)
}

fn submit_error(error: SubmitRefused) -> Error {
    // Don't echo the environment, command or a runner diagnostic back into a tool error.
    refused(match error {
        SubmitRefused::Limit(limit) => {
            return Error::new(ErrorCode::JobLimit).with("limit", limit as i64)
        }
        SubmitRefused::Disabled(_) => "class_disabled",
        SubmitRefused::Off => "off",
        SubmitRefused::Invalid(_) => "arguments",
        SubmitRefused::EnvRefused(_) => "environment",
        SubmitRefused::Checkout => "checkout",
        SubmitRefused::Confinement => "confinement",
        SubmitRefused::AgentNotRunning => "agent_not_running",
        SubmitRefused::AgentRestartNeeded => "agent_restart_needed",
    })
}

fn cancel_error(error: CancelRefused) -> Error {
    Error::new(match error {
        CancelRefused::Unknown => ErrorCode::JobUnknown,
        CancelRefused::NotYours => ErrorCode::JobNotYours,
    })
}

fn queue(row: &mut Value, position: u32, waits_for: Option<WaitsFor>) {
    row["position"] = json!(position);
    if let Some(reason) = waits_for {
        row["waits_for"] = json!(match reason {
            WaitsFor::Slot => "slot",
            WaitsFor::Cpu => "cpu",
            WaitsFor::Memory => "memory",
            WaitsFor::Exclusive => "exclusive",
        });
    }
}

/// The word for an end that is not the job's own. Nothing of a job that was `not_started_*` ran, nor of a confined one that was
/// `memory_cap_not_set`.
fn end_reason(ended: &Ended) -> Option<String> {
    Some(match ended {
        Ended::Exit(_) | Ended::Cancelled => return None,
        Ended::Timeout { .. } => "time_limit".into(),
        Ended::MemoryCap => "memory_cap".into(),
        Ended::NodeRestart => "node_restart".into(),
        Ended::AgentGone => "agent_gone".into(),
        Ended::Refused("memory_cap") => "memory_cap_not_set".into(),
        Ended::Refused(why) => format!("not_started_{why}"),
    })
}

struct Local {
    runner: Arc<Runner>,
    identities: Arc<IdentitiesSlot>,
    chat: Arc<crate::chat::ChatBoard>,
}

impl Local {
    fn status(&self, job: &JobView) -> Value {
        let state = job.state();
        let mut row = json!({"job_id":tools::id_text(&job.id),"state":match state{
            JobState::Waiting=>"waiting", JobState::Running=>"running",JobState::Done=>"done",JobState::Cancelled=>"cancelled",
            JobState::Ended|JobState::Unspecified=>"ended",
        }});
        if state == JobState::Waiting {
            queue(&mut row, job.position, job.waits_for);
        }
        if let Some(start) = job.started_ms {
            row["started_ms"] = json!(start);
            if let Some(end) = job.ended_ms {
                row["duration_ms"] = json!(end.saturating_sub(start));
            }
        }
        if let Some(Ended::Exit(exit)) = &job.ended {
            row["exit"] = json!(exit);
        }
        // Why it ended without an exit of its own (t-13310): `ended` alone does not tell an agent whether anything of it ran.
        if let Some(reason) = job.ended.as_ref().and_then(end_reason) {
            row["reason"] = json!(reason);
        }
        // Null: the system holds it to no cap (a watched one, macOS, may still be ended over its limit).
        if job.started_ms.is_some() {
            row["memory_cap_bytes"] = json!(job.memory_cap_bytes);
        }
        if let Some(peak) = job.memory_peak_bytes {
            row["memory_peak_bytes"] = json!(peak);
        }
        if let Some(cpu) = job.cpu_ms {
            row["cpu_ms"] = json!(cpu);
        }
        if let Some(tail) = &job.tail {
            row["tail"] = json!(crate::flow_checks::tail(tail.as_bytes(), &|s| self
                .chat
                .redact_text(s)));
            row["tail_untrusted"] = json!(true);
        }
        if let Some(path) = job.log.as_ref().and_then(|p| p.to_str()) {
            row["log"] = json!(path);
        }
        row
    }
}

fn owned_by(job: &JobView, owner: &agora_core::team::AgentIdentity) -> bool {
    job.agent == owner.agent && job.first_run.as_ref() == Some(owner.first_run.as_bytes())
}
impl Local {
    fn notice(&self, job: &JobView) -> String {
        let mut row = self.status(job);
        if let Some(map) = row.as_object_mut() {
            map.remove("log");
        }
        row.to_string()
    }
}
impl Service for Local {
    fn snapshot(&self) -> Vec<agora_protocol::v1::JobChanged> {
        self.runner.snapshot()
    }
    fn cancel_owner(&self, id: JobId) -> Result<(), Error> {
        self.runner.cancel(By::Owner, id).map_err(cancel_error)
    }
    fn tail(&self, id: JobId) -> Result<agora_protocol::v1::JobTailReadResult, Error> {
        let (tail, cut) = self
            .runner
            .tail(id)
            .filter(|(s, _)| s.len() <= 4096)
            .ok_or_else(|| Error::new(ErrorCode::JobUnknown))?;
        let tail = crate::flow_checks::tail(tail.as_bytes(), &|s| self.chat.redact_text(s));
        Ok(agora_protocol::v1::JobTailReadResult { tail, cut })
    }

    fn enabled(&self) -> bool {
        self.runner.enabled()
    }

    fn decided(&self) -> bool {
        self.runner.decided()
    }

    fn stop_waiting(&self) {
        self.runner.stop_waiting();
    }

    fn call(&self, agent: &AgentId, call: Call) -> Result<Option<Value>, Error> {
        if !self.enabled() {
            return Err(refused("off"));
        }
        let ledger = self
            .identities
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let owner = ledger
            .and_then(|l| l.identity(agent))
            .filter(|i| &i.agent == agent)
            .ok_or_else(|| refused("agent_not_running"))?;
        Ok(Some(match call {
            Call::Submit(req) => {
                let req = JobRequest {
                    argv: req.argv,
                    cwd: req.cwd,
                    class: Class::try_from(req.class).map_err(|_| refused("arguments"))?,
                    exclusive: req.exclusive,
                    timeout_s: req.timeout_s,
                    env: req.env,
                    note: req.note,
                };
                let result = self.runner.submit(agent, req).map_err(submit_error)?;
                let mut row = json!({"job_id":tools::id_text(&result.job_id)});
                queue(&mut row, result.position, result.waits_for);
                row
            }
            Call::Status(id) => {
                let jobs: Vec<Value> = self
                    .runner
                    .status(agent, id)
                    .iter()
                    .filter(|j| owned_by(j, &owner) && id.is_none_or(|id| j.id == id))
                    .map(|j| self.status(j))
                    .collect();
                json!({"jobs":jobs})
            }
            Call::Wait(id, _) => {
                let Some(job) = self
                    .runner
                    .wait(agent, id, Duration::ZERO)
                    .map_err(|_| Error::new(ErrorCode::JobUnknown))?
                else {
                    return Ok(None);
                };
                if !owned_by(&job, &owner) || job.id != id {
                    return Err(Error::new(ErrorCode::JobUnknown));
                }
                self.status(&job)
            }
            Call::Cancel(id) => {
                self.runner
                    .cancel(By::Agent(agent.clone()), id)
                    .map_err(cancel_error)?;
                json!({"ok":true})
            }
        }))
    }
}

impl MeshServer {
    pub(crate) fn set_jobs(
        self: &Arc<Self>,
        runner: Arc<Runner>,
        chat: Arc<crate::chat::ChatBoard>,
        events: &Arc<crate::daemon::EventSink>,
    ) {
        let local = Arc::new(Local {
            runner: Arc::clone(&runner),
            identities: Arc::clone(&self.identities),
            chat,
        });
        let service = Arc::downgrade(&local);
        if self.jobs.runner.set(local).is_err() {
            return;
        }
        let (mesh, sink) = (Arc::downgrade(self), Arc::downgrade(events));
        runner.on_change(Box::new(move |job| {
            if let (Some(mesh), Some(events), Some(service)) =
                (mesh.upgrade(), sink.upgrade(), service.upgrade())
            {
                if service.enabled() {
                    mesh.job_changed(&events, job, &service);
                }
            }
        }));
        self.restate_jobs(events);
    }

    pub(crate) fn jobs_enabled(&self) -> bool {
        self.jobs.enabled()
    }

    /// Whether this node knows yet if it runs jobs; `false` until the runner is set (`set_jobs`, at the node's start).
    pub(crate) fn jobs_decided(&self) -> bool {
        self.jobs.runner.get().is_some_and(|s| s.decided())
    }

    /// After a wait for that answer: whatever it is now stands, and no later dial waits again.
    pub(crate) fn jobs_stop_waiting(&self) {
        if let Some(s) = self.jobs.runner.get() {
            s.stop_waiting();
        }
    }

    pub(crate) fn restate_jobs(&self, events: &crate::daemon::EventSink) {
        if let Some(service) = self.jobs.runner.get().filter(|s| s.enabled()) {
            let _order = self.jobs.publish.lock().unwrap_or_else(|e| e.into_inner());
            for job in service.snapshot() {
                events.report_job(job);
            }
        }
    }

    /// ADR-0210: how many jobs of each agent wait or run.
    pub(crate) fn open_jobs(&self) -> std::collections::BTreeMap<String, u32> {
        use agora_protocol::v1::JobState;
        let mut out = std::collections::BTreeMap::new();
        if let Some(service) = self.jobs.runner.get().filter(|s| s.enabled()) {
            for job in service.snapshot() {
                if matches!(job.state(), JobState::Waiting | JobState::Running) {
                    *out.entry(job.agent_id).or_default() += 1;
                }
            }
        }
        out
    }

    pub(super) fn job_identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
        let ledger = self
            .identities
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        ledger.identity(agent).filter(|i| &i.agent == agent)
    }

    pub(crate) fn forget_job_inbox(&self, agent: &AgentId) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget_job_inbox(agent);
    }

    fn job_changed(&self, events: &crate::daemon::EventSink, job: &JobView, service: &Local) {
        let Some(owner) = self.job_identity(&job.agent).filter(|i| owned_by(job, i)) else {
            return;
        };
        {
            let _order = self.jobs.publish.lock().unwrap_or_else(|e| e.into_inner());
            events.report_job(job.into());
        }
        if job.ended.is_some() {
            let body = service.notice(job);
            let mut broker = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            // Forget can race the callback. Check again at the point of delivery.
            if self.job_identity(&job.agent).as_ref() == Some(&owner) {
                broker.bind_job_inbox(owner.clone());
                broker.job_done(owner, body, now_ms());
            }
        }
    }

    pub(crate) fn cancel_job(&self, id: JobId) -> Result<(), Error> {
        self.jobs
            .runner
            .get()
            .filter(|s| s.enabled())
            .ok_or_else(|| refused("off"))?
            .cancel_owner(id)
    }

    pub(crate) fn job_tail(
        &self,
        id: JobId,
    ) -> Result<agora_protocol::v1::JobTailReadResult, Error> {
        self.jobs
            .runner
            .get()
            .filter(|s| s.enabled())
            .ok_or_else(|| refused("off"))?
            .tail(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn job_refusals_do_not_echo_environment_values() {
        let error = submit_error(SubmitRefused::EnvRefused("private-value".into()));
        assert_eq!(error.code, ErrorCode::JobRefused);
        assert!(!format!("{error:?}").contains("private-value"));
        assert_eq!(
            cancel_error(CancelRefused::NotYours).code,
            ErrorCode::JobNotYours
        );
        assert_eq!(
            submit_error(SubmitRefused::Limit(4)).code,
            ErrorCode::JobLimit
        );
    }

    /// ADR-0197 (agent-249's M1): the node's answer on jobs is unknown while no runner is set, and known once its runner decides.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn the_nodes_answer_on_jobs_is_known_only_once_its_runner_decides() {
        let dir = std::env::temp_dir().join(format!("agora-job-decided-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = MeshServer::new(&dir, Limits::default()).unwrap();
        assert!(!server.jobs_decided(), "no runner yet");
        let runner = Arc::new(Runner::new());
        let local: Arc<dyn Service> = Arc::new(Local {
            runner: Arc::clone(&runner),
            identities: Arc::default(),
            chat: Arc::default(),
        });
        assert!(server.jobs.runner.set(local).is_ok());
        assert!(!server.jobs_decided(), "a runner not decided yet");
        runner.decide_off();
        assert!(server.jobs_decided() && !server.jobs_enabled());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn job_notice_has_only_redacted_structured_output() {
        use crate::credentials::{Secret, SecretStore};
        let dir = std::env::temp_dir().join(format!("agora-job-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let secret = "synthetic-job-only-NEVER-SHOW";
        let secrets = SecretStore::in_data(&dir);
        secrets.set("TOKEN", &Secret::new(secret).unwrap()).unwrap();
        let store = crate::transcript::Store::new(&dir, Default::default(), Some(secrets));
        let local = Local {
            runner: Arc::new(Runner::new()),
            identities: Arc::default(),
            chat: Arc::new(crate::chat::ChatBoard::saving(Arc::new(store))),
        };
        let mut job = JobView {
            id: [3; 16],
            agent: AgentId::new("agent-3"),
            first_run: Some([7; 16]),
            class: Class::Test,
            exclusive: false,
            position: 0,
            waits_for: None,
            submitted_ms: 100,
            started_ms: Some(110),
            ended_ms: Some(133),
            ended: Some(Ended::Exit(7)),
            memory_peak_bytes: Some(800),
            cpu_ms: Some(4),
            memory_cap_bytes: None,
            io_lowered: None,
            note: "not-a-notice".into(),
            tail: None,
            log: Some("private.log".into()),
        };
        for line in [
            format!(
                "Authorization: Bearer {secret}\nNAME={secret}\nkey={secret}\n\"escape\"\u{1b}"
            ),
            format!("{secret}{}", "á".repeat(2044)),
            "\"\n".repeat(2048),
        ] {
            job.tail = Some(line);
            let body = local.notice(&job);
            assert!(body.len() <= Limits::default().max_body_bytes);
            let value: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(value["tail_untrusted"], true);
            assert_eq!(value["duration_ms"], 23);
            assert_eq!(value["exit"], 7);
            assert_eq!(value["memory_peak_bytes"], 800);
            assert_eq!(value["cpu_ms"], 4);
            let tail = value["tail"].as_str().unwrap();
            assert!(!tail.is_empty() && tail.len() <= 4096);
            assert!(!tail.contains('\u{1b}'));
            assert!(
                !body.contains("VER-SHOW")
                    && !body.contains("not-a-notice")
                    && !body.contains("private.log")
            );
        }
        let status = local.status(&job);
        assert!(status.get("reason").is_none(), "{status}");
        assert_eq!(status.get("memory_cap_bytes"), Some(&Value::Null));
        for (ended, word) in [
            (Ended::Timeout { limit_s: 60 }, Some("time_limit")),
            (Ended::MemoryCap, Some("memory_cap")),
            (Ended::NodeRestart, Some("node_restart")),
            (Ended::AgentGone, Some("agent_gone")),
            (Ended::Refused("memory_cap"), Some("memory_cap_not_set")),
            (Ended::Refused("checkout"), Some("not_started_checkout")),
            (Ended::Cancelled, None),
        ] {
            let mut job = job.clone();
            job.ended = Some(ended);
            job.memory_cap_bytes = Some(5);
            let row = local.status(&job);
            assert_eq!(row["reason"].as_str(), word, "{row}");
            assert_eq!(row["memory_cap_bytes"], 5);
        }
        let owner = agora_core::team::AgentIdentity {
            node: agora_core::NodeId::new("fixture"),
            agent: job.agent.clone(),
            first_run: agora_core::RunId::new([7; 16]),
        };
        assert!(owned_by(&job, &owner));
        job.first_run = Some([9; 16]);
        assert!(!owned_by(&job, &owner));
        job.first_run = None;
        assert!(!owned_by(&job, &owner));
        assert_eq!(status["log"], "private.log");
        let event = agora_protocol::v1::JobChanged::from(&job);
        assert_eq!(event.exit, 7);
        assert!(!format!("{event:?}").contains("VER-SHOW"));
        // Exercise the same code the runner invokes, with a synthetic ledger and no subprocess.
        struct Ledger(agora_core::team::AgentIdentity);
        impl AgentIdentities for Ledger {
            fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
                (self.0.agent == *agent).then(|| self.0.clone())
            }
        }
        let mesh = MeshServer::new(&dir.join("mesh"), Limits::default()).unwrap();
        mesh.set_agent_identities(Arc::new(Ledger(owner.clone())));
        let events = crate::daemon::EventSink::open(&dir.join("events"), "fixture").unwrap();
        mesh.mesh.lock().unwrap().register(AgentInfo {
            id: job.agent.clone(),
            kind: "fixture".into(),
            node: "fixture".into(),
            project: "p".into(),
            label: "fixture".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        mesh.job_changed(&events, &job, &local);
        assert!(mesh
            .mesh
            .lock()
            .unwrap()
            .inbox(&job.agent, None, 10)
            .unwrap()
            .is_empty());
        job.first_run = Some([7; 16]);
        mesh.job_changed(&events, &job, &local);
        let mail = mesh
            .mesh
            .lock()
            .unwrap()
            .inbox(&job.agent, None, 10)
            .unwrap();
        assert_eq!(mail.len(), 1);
        assert_eq!(mail[0].kind, "job_done");
        assert!(!mail[0].body.contains("VER-SHOW"));
        let sent = events.events_after(0);
        assert!(sent
            .iter()
            .any(|e| matches!(&e.body,Some(Body::JobChanged(j)) if j.exit==7)));
        assert!(!sent
            .iter()
            .any(|e| matches!(&e.body, Some(Body::MessagePosted(_)))));
        drop((events, mesh));

        drop(local);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn job_wait_capacity_is_shared_between_agents() -> Result<(), Error> {
        let jobs = Arc::new(Jobs::default());
        let reserve = |i: usize| {
            jobs.reserve(
                &AgentId::new(format!("a{i}")),
                &json!(1),
                [0; 16],
                Duration::from_secs(30),
            )
        };
        let mut held: Vec<_> = (0..MAX_JOB_WAITS_NODE)
            .map(reserve)
            .collect::<Result<_, _>>()?;
        assert!(reserve(MAX_JOB_WAITS_NODE).is_err());
        held.pop();
        assert!(reserve(MAX_JOB_WAITS_NODE).is_ok());
        Ok(())
    }
}
