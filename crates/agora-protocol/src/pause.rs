//! ADR-0210: the bytes a trusted device signs for an `AgentsPause` (`agora-agents-pause-v1`) and an `AgentsResume`
//! (`agora-agents-resume-v1`) sent over the hub. One place for the node; the web window builds the same bytes (vectors:
//! `schema/fixtures/signing/agents-pause-v1.json` and `agents-resume-v1.json`). Pure: no hashing, no I/O.
//!
//! Each binds every field the node acts on, so a hub can neither widen the scope nor turn "wait for me" into "go on". The two domains
//! differ from each other and from a single agent's resume, so none of the three signatures stands for another. The nonce and the end
//! time are in the signed bytes and checked as a directory action's are (the same single-use nonce cache).

use crate::signing::field;
use crate::v1::AgentsPauseAfterRestart;

/// It holds text, numbers and its rows, all with a full equality; the generator leaves the mark off a message with repeated messages.
impl Eq for crate::v1::AgentsPauseChanged {}

/// What an `AgentsPause` asks for, each text as its SHA-256.
#[derive(Debug, Clone, Copy)]
pub struct PauseRequest<'a> {
    pub node_id: &'a str,
    pub pause_id: &'a str,
    /// Empty: every agent of the machine.
    pub project_id: &'a str,
    pub message_sha256: &'a [u8; 32],
    pub off_message_sha256: &'a [u8; 32],
    pub wait_ms: u64,
    pub after_restart: AgentsPauseAfterRestart,
    pub save_setting: bool,
}

/// The signed bytes of an `AgentsPause`: `agora-agents-pause-v1`, one NUL byte, then `F(node_id) F(pause_id) F(project_id)
/// F(message_sha256) F(off_message_sha256) F(wait_ms) F(after_restart) F(save_setting) F(nonce) F(expires_at_ms)`: the hashes as their 32
/// bytes, the numbers as canonical decimals, `after_restart` as its number in the schema, the bool as `1` or `0`.
pub fn pause_message(p: &PauseRequest<'_>, nonce: &str, expires_at_ms: u64) -> Vec<u8> {
    let mut out = b"agora-agents-pause-v1\0".to_vec();
    for x in [p.node_id, p.pause_id, p.project_id] {
        field(&mut out, x.as_bytes());
    }
    field(&mut out, p.message_sha256);
    field(&mut out, p.off_message_sha256);
    let number = |n: u64| n.to_string();
    for x in [
        &number(p.wait_ms),
        &(p.after_restart as i32).to_string(),
        &number(u64::from(p.save_setting)),
        nonce,
        &number(expires_at_ms),
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}

/// The signed bytes of an `AgentsResume`: `agora-agents-resume-v1`, one NUL byte, then `F(node_id) F(pause_id) F(project_id) F(nonce)
/// F(expires_at_ms)`, the end time as a canonical decimal.
pub fn resume_message(
    node_id: &str,
    pause_id: &str,
    project_id: &str,
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let mut out = b"agora-agents-resume-v1\0".to_vec();
    for x in [
        node_id,
        pause_id,
        project_id,
        nonce,
        &expires_at_ms.to_string(),
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}
