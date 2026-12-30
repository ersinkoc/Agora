//! Canonical bytes of a device's decision on a node-local Review report (ADR-0125 Amendment A), and of a Return with words (Amendment E).

use crate::v1::{LocalTaskReviewDecide, TaskReview, TaskReviewDecision, TaskReviewState};

/// The most bytes of UTF-8 a person's words with a Return may have (ADR-0125 Amendment E).
pub const RETURN_NOTE_MAX_BYTES: usize = 1024;

/// May `note` go with `decision`? No words always may; words only with a Return, at most [`RETURN_NOTE_MAX_BYTES`], and with no control
/// character other than a line break.
pub fn return_note_ok(note: &str, decision: TaskReviewDecision) -> bool {
    note.is_empty()
        || (decision == TaskReviewDecision::Return
            && note.len() <= RETURN_NOTE_MAX_BYTES
            && !note.chars().any(|c| c.is_control() && c != '\n'))
}

/// May a kept report hold its `return_note`? Only one that was returned, within the bounds of [`return_note_ok`].
pub fn kept_note_ok(review: &TaskReview) -> bool {
    let returned = review.state() == TaskReviewState::Returned;
    review.return_note.is_empty()
        || (returned && return_note_ok(&review.return_note, TaskReviewDecision::Return))
}

/// Encodes the writer, project, task, revision, decision and authorization identity.
/// An absent authorization or an unknown decision cannot be signed. Nor can a request with words: these bytes would not cover them
/// ([`signed_message_v2`] does).
pub fn signed_message(writer: &str, request: &LocalTaskReviewDecide) -> Option<Vec<u8>> {
    if !request.return_note.is_empty() {
        return None;
    }
    encode(b"agora-local-task-review-v1\0", writer, request, None)
}

/// Amendment E: the bytes of a Return with words, the fields of [`signed_message`] and then the words, under a domain of its own.
/// `None` without words (those are signed as before) and for words [`return_note_ok`] refuses.
pub fn signed_message_v2(writer: &str, request: &LocalTaskReviewDecide) -> Option<Vec<u8>> {
    let note = request.return_note.as_str();
    if note.is_empty() || !return_note_ok(note, request.decision()) {
        return None;
    }
    encode(b"agora-local-task-review-v2\0", writer, request, Some(note))
}

fn encode(
    domain: &[u8],
    writer: &str,
    request: &LocalTaskReviewDecide,
    note: Option<&str>,
) -> Option<Vec<u8>> {
    let authorization = request.authorization.as_ref()?;
    let decision = match request.decision() {
        TaskReviewDecision::Accept => "accept",
        TaskReviewDecision::Return => "return",
        TaskReviewDecision::Unspecified => return None,
    };
    let revision = request.report_revision.to_string();
    let expiry = authorization.expires_at_ms.to_string();
    let mut out = domain.to_vec();
    for field in [
        writer,
        &request.project_id,
        &request.task_id,
        &revision,
        decision,
        &authorization.device_id,
        &authorization.nonce,
        &expiry,
    ]
    .into_iter()
    .chain(note)
    {
        out.extend_from_slice(field.len().to_string().as_bytes());
        out.push(b':');
        out.extend_from_slice(field.as_bytes());
    }
    Some(out)
}
