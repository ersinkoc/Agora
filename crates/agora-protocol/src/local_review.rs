//! Canonical bytes of a device's decision on a node-local Review report (ADR-0125 Amendment A).

use crate::v1::{LocalTaskReviewDecide, TaskReviewDecision};

/// Encodes the writer, project, task, revision, decision and authorization identity.
/// An absent authorization or an unknown decision cannot be signed.
pub fn signed_message(writer: &str, request: &LocalTaskReviewDecide) -> Option<Vec<u8>> {
    let authorization = request.authorization.as_ref()?;
    let decision = match request.decision() {
        TaskReviewDecision::Accept => "accept",
        TaskReviewDecision::Return => "return",
        TaskReviewDecision::Unspecified => return None,
    };
    let revision = request.report_revision.to_string();
    let expiry = authorization.expires_at_ms.to_string();
    let mut out = b"agora-local-task-review-v1\0".to_vec();
    for field in [
        writer,
        &request.project_id,
        &request.task_id,
        &revision,
        decision,
        &authorization.device_id,
        &authorization.nonce,
        &expiry,
    ] {
        out.extend_from_slice(field.len().to_string().as_bytes());
        out.push(b':');
        out.extend_from_slice(field.as_bytes());
    }
    Some(out)
}
