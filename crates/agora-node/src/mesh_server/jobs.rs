//! ADR-0197. Hold a pending reply on the socket's existing poll loop. Never
//! park a worker or hold the broker lock for a job.
use super::*;
use agora_mesh::mcp::jobs::{self as tools, Call, JobId};
use agora_protocol::{Error, ErrorCode};
use std::sync::OnceLock;

const MAX_JOB_WAITS_NODE: usize = 8;

pub(super) trait Service: Send + Sync {
    fn enabled(&self) -> bool;
    /// Only a still-open wait returns None. Even that check must be nonblocking.
    fn call(&self, agent: &AgentId, call: Call) -> Result<Option<Value>, Error>;
}

#[derive(Default)]
pub(super) struct Jobs {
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

#[cfg(test)]
mod tests {
    use super::*;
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
