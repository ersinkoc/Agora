//! ADR-0163 Amendment B: the exact bytes a person's device signs for a Mark done or Send to review sent to a machine's own board
//! (`BoardEdit.finish` with `BoardTaskFinish.authorization`). Shared by the node that checks it, the terminal client that signs it and
//! the web window's own copy, which the vectors in `schema/fixtures/signing/board-finish-v1.json` keep equal: the domain, one NUL, then
//! each field as its byte length, `:`, the field.

use crate::v1::{BoardTaskFinish, TaskFinishTarget};

/// The bytes signed for `finish` on `writer`'s board of `project_id`: the domain `agora-board-finish-v1`, then the machine, the project,
/// the task, the target (`done` or `review`), the claim revision, the reason, the device, the nonce and the expiry. `None` without an
/// authorization or a known target.
pub fn signed_message(writer: &str, project_id: &str, finish: &BoardTaskFinish) -> Option<Vec<u8>> {
    let authorization = finish.authorization.as_ref()?;
    let target = match TaskFinishTarget::try_from(finish.target).ok()? {
        TaskFinishTarget::Done => "done",
        TaskFinishTarget::Review => "review",
        TaskFinishTarget::Unspecified => return None,
    };
    let revision = finish.claim_revision.to_string();
    let expiry = authorization.expires_at_ms.to_string();
    let mut out = b"agora-board-finish-v1\0".to_vec();
    for field in [
        writer,
        project_id,
        &finish.task_id,
        target,
        &revision,
        &finish.reason,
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
