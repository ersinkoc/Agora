//! ADR-0130 Amendment C (t-6547): an agent's read of its own project's channel notices (`BoardCall { tool: "project_notices" }`), answered
//! by the hub alone from the store a window's `ProjectNoticesPage` reads. Read only: nothing is written, marked or woken. A notice carries
//! no free text, only ids, a time and the channel's name.

use agora_protocol::ErrorCode;
use serde_json::{json, Value};

use super::*;

/// How far back an agent reads (the hub keeps notices 30 days).
pub(crate) const AGENT_WINDOW_MS: u64 = 7 * 24 * 3_600_000;
/// At most one read a second per run: a faster one that asks the same is given the last answer again, one that asks for another page
/// is refused `mesh.rate_limited` (the code's contract has no parameter: the wait is under a second), so a fast pager never gets the
/// first page again as if it were the next.
pub(crate) const READ_EVERY_MS: u64 = 1_000;
/// The most notices a page holds, and how many when the call names no limit.
pub(crate) const PAGE_MAX: usize = 20;
const PAGE_DEFAULT: usize = 10;

/// The runs' last reads within [`READ_EVERY_MS`] (memory only), keyed by machine, agent and run, with what each asked (`after`, `limit`)
/// and was answered: one entry per run that read in the last second, older ones dropped at each read.
#[derive(Default)]
pub(crate) struct Reads(std::collections::HashMap<(String, String, [u8; 16]), LastRead>);

pub(crate) struct LastRead {
    at_ms: u64,
    asked: (Option<String>, usize),
    result: Value,
}

impl Hub {
    /// `project_notices { after?, limit? }` for the run `call.from_run_id` of agent `call.from_agent` of `node`, in the project the node
    /// registered it in. In order: the link's capability, the arguments, the caller (a running agent of that machine in that project,
    /// the run the call names, on a machine that holds a folder of the project), the run's rate, then the page.
    pub(crate) fn project_notices_call(
        &self,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        now_ms: u64,
    ) -> crate::board::Answer {
        use crate::board::{answer, tool_error, Verdict};
        let fail = |code: ErrorCode, k: &str, v: &str| {
            answer(Verdict::Done {
                result: tool_error(code, k, v),
                is_error: true,
            })
        };
        let cap = agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1;
        if !self.router.has_capability(node, cap) {
            return fail(ErrorCode::ProtocolCapabilityMissing, "capability", cap);
        }
        let Some((after, limit)) = arguments(&call.arguments_json) else {
            return fail(ErrorCode::ProtocolInvalidMessage, "field", "arguments_json");
        };
        let project = agora_core::fold_project_id(&call.project_id).into_owned();
        let forbidden = || {
            fail(
                ErrorCode::AuthForbidden,
                "action",
                agora_mesh::mcp::PROJECT_NOTICES_TOOL,
            )
        };
        let Ok(run) = <[u8; 16]>::try_from(call.from_run_id.as_slice()) else {
            return forbidden();
        };
        let mut g = self.lock();
        let caller = crate::projection::qualified(node, &call.from_agent);
        let running = g.view.agents.get(&caller).is_some_and(|a| {
            a.running
                && !a.forgotten
                && a.node_id == node
                && a.run_id == Some(run)
                && agora_core::fold_project_id(&a.project_id) == project
        });
        let nodes = crate::board::nodes_with(&g.view, &project);
        if !running || !nodes.iter().any(|n| n == node) {
            return forbidden();
        }
        let key = (node.to_string(), call.from_agent.clone(), run);
        g.notice_reads
            .0
            .retain(|_, last| now_ms.saturating_sub(last.at_ms) < READ_EVERY_MS);
        if let Some(last) = g.notice_reads.0.get(&key) {
            if last.asked == (after.clone(), limit) {
                return answer(Verdict::Done {
                    result: last.result.clone(),
                    is_error: false,
                });
            }
            let error =
                json!({"error": {"code": ErrorCode::MeshRateLimited.as_str(), "params": {}}});
            return answer(Verdict::Done {
                result: json!({"content": [{"type": "text", "text": error.to_string()}], "isError": true}),
                is_error: true,
            });
        }
        let review = g.view.review_projects.contains(&project);
        let shared = nodes.len() >= 2;
        let read = crate::project_notice::settings(self.store(), &project).and_then(|s| {
            crate::project_notice::agent_page(
                self.store(),
                &project,
                after.as_deref(),
                limit,
                now_ms.saturating_sub(AGENT_WINDOW_MS),
            )
            .map(|page| (s.channel, page))
        });
        let Ok((channel, (notices, more))) = read else {
            return fail(ErrorCode::Internal, "incident_id", "project_notices.read");
        };
        let mut page = json!({
            "notices": notices
                .iter()
                .map(|n| json!({
                    "notice_id": n.notice_id,
                    "task_id": n.task_id,
                    "accepted_ms": n.accepted_ms,
                    "channel": n.channel,
                }))
                .collect::<Vec<_>>(),
            "more": more,
        });
        let inactive = if !review {
            Some("review_off")
        } else if !shared {
            Some("not_shared")
        } else if channel.is_empty() {
            Some("no_channel")
        } else {
            None
        };
        if let Some(reason) = inactive {
            page["inactive_reason"] = json!(reason);
        }
        let result =
            json!({"content": [{"type": "text", "text": page.to_string()}], "isError": false});
        g.notice_reads.0.insert(
            key,
            LastRead {
                at_ms: now_ms,
                asked: (after, limit),
                result: result.clone(),
            },
        );
        answer(Verdict::Done {
            result,
            is_error: false,
        })
    }
}

/// The call's `after` and limit, or `None` for arguments the tool does not take: only `after` (a notice id, 1 to 64 printable
/// characters) and `limit` (1 to [`PAGE_MAX`]).
fn arguments(json: &str) -> Option<(Option<String>, usize)> {
    let args: Value = if json.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(json).ok()?
    };
    let args = args.as_object()?;
    let mut after = None;
    let mut limit = PAGE_DEFAULT;
    for (key, value) in args {
        match (key.as_str(), value) {
            ("after", Value::String(s))
                if (1..=64).contains(&s.len()) && !s.chars().any(char::is_control) =>
            {
                after = Some(s.clone());
            }
            ("limit", v) => {
                limit = usize::try_from(v.as_u64()?)
                    .ok()
                    .filter(|n| (1..=PAGE_MAX).contains(n))?;
            }
            _ => return None,
        }
    }
    Some((after, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_after_and_a_limit_of_one_to_twenty_are_taken() {
        assert_eq!(arguments(""), Some((None, PAGE_DEFAULT)));
        assert_eq!(arguments("{}"), Some((None, PAGE_DEFAULT)));
        assert_eq!(
            arguments(r#"{"after":"ab12","limit":20}"#),
            Some((Some("ab12".into()), 20))
        );
        for bad in [
            r#"{"limit":0}"#,
            r#"{"limit":21}"#,
            r#"{"limit":"5"}"#,
            r#"{"after":""}"#,
            r#"{"after":7}"#,
            r#"{"project_id":"p"}"#,
            "[]",
            "not json",
        ] {
            assert_eq!(arguments(bad), None, "{bad}");
        }
        assert_eq!(
            arguments(&format!(r#"{{"after":"{}"}}"#, "a".repeat(65))),
            None
        );
    }
}
