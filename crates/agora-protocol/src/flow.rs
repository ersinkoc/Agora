//! ADR-0169 (t-6001): the bytes the project's owner signs to enable a flow (`agora-flow-enable-v1`), and the statement's own rules. One
//! place for the writer, the node and the window's vectors (`schema/fixtures/signing/flow-enable-v1.json`). Pure: no hashing, no I/O; a
//! checker hashes `flow` itself and compares it with `flow_sha256`.

use crate::signing::{field, nonce_ok};
use crate::v1::{flow_role_binding, FlowBudget, FlowRoleBinding, FlowStatement, TeamRole};

const DOMAIN: &[u8] = b"agora-flow-enable-v1\0";

/// The longest a flow's TOML may be (ADR-0169 decision 1: a small graph).
pub const MAX_FLOW_BYTES: usize = 64 * 1024;
/// How many role slots one flow may bind.
pub const MAX_BINDINGS: usize = 32;
/// The longest a flow runs once enabled (ADR-0169 decision 7: at most 24 hours, as ADR-0155's grants).
pub const MAX_FLOW_MS: u64 = 24 * 60 * 60 * 1000;
/// How far a statement's signing time may be from the checking machine's clock, either way (as for the leader's grant).
pub const ISSUE_WINDOW_MS: u64 = crate::team_grant::ISSUE_WINDOW_MS;

/// The budget of decision 7 when the statement leaves a limit at zero, and the widest each may be signed.
pub const DEFAULT_TASKS: u32 = 10;
pub const DEFAULT_STEPS_PER_TASK: u32 = 50;
pub const DEFAULT_CHECKS_PER_HOUR: u32 = 20;
pub const TASKS_CAP: u32 = 100;
pub const STEPS_PER_TASK_CAP: u32 = 500;
pub const CHECKS_PER_HOUR_CAP: u32 = 120;

/// A team role as the signed bytes name it.
fn role_word(role: i32) -> Option<&'static str> {
    Some(match TeamRole::try_from(role).ok()? {
        TeamRole::Leader => "leader",
        TeamRole::Developer => "developer",
        TeamRole::Reviewer => "reviewer",
        TeamRole::Communications => "communications",
        TeamRole::BoardKeeper => "board_keeper",
        TeamRole::Unspecified => return None,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One binding as signed: `F(slot) F("role") F(role word)`, or `F(slot) F("agent") F(node_id) F(agent_id) F(hex first run)`. An unset
/// or unknown target is signed as `F(slot) F("")`, which [`shape`] refuses.
fn binding_bytes(out: &mut Vec<u8>, b: &FlowRoleBinding) {
    field(out, b.slot.as_bytes());
    match &b.to {
        Some(flow_role_binding::To::Role(r)) => {
            field(out, b"role");
            field(out, role_word(*r).unwrap_or("").as_bytes());
        }
        Some(flow_role_binding::To::Agent(a)) => {
            field(out, b"agent");
            field(out, a.node_id.as_bytes());
            field(out, a.agent_id.as_bytes());
            field(out, hex(&a.first_run_id).as_bytes());
        }
        None => field(out, b""),
    }
}

/// The budget as signed: each limit with its default filled in, so a zero and the default sign the same text.
fn budget_of(b: Option<&FlowBudget>) -> (u32, u32, u32) {
    let or = |v: u32, d: u32| if v == 0 { d } else { v };
    let b = b.cloned().unwrap_or_default();
    (
        or(b.tasks, DEFAULT_TASKS),
        or(b.steps_per_task, DEFAULT_STEPS_PER_TASK),
        or(b.checks_per_hour, DEFAULT_CHECKS_PER_HOUR),
    )
}

/// The signed bytes: the domain, then `F(project_id) F(name) F(hex flow_sha256) F(bindings) F(tasks) F(steps_per_task)
/// F(checks_per_hour) F("1"|"0" include_skip_permissions) F(team_version) F(issued_at_ms) F(expires_at_ms) F(nonce)
/// F(signer_device_id)`, where `F(bindings)` frames each binding's own fields in the order the statement carries them (sorted by slot,
/// see [`shape`]) and the numbers are canonical decimals. The flow's bytes are signed through their SHA-256; the signature is not part
/// of the bytes, the signer's id is.
pub fn message_of(s: &FlowStatement) -> Vec<u8> {
    let mut bindings = Vec::new();
    for b in &s.bindings {
        let mut one = Vec::new();
        binding_bytes(&mut one, b);
        field(&mut bindings, &one);
    }
    let (tasks, steps, checks) = budget_of(s.budget.as_ref());
    let mut out = DOMAIN.to_vec();
    for x in [
        s.project_id.as_bytes(),
        s.name.as_bytes(),
        hex(&s.flow_sha256).as_bytes(),
        &bindings,
        tasks.to_string().as_bytes(),
        steps.to_string().as_bytes(),
        checks.to_string().as_bytes(),
        if s.include_skip_permissions {
            b"1".as_slice()
        } else {
            b"0".as_slice()
        },
        s.team_version.to_string().as_bytes(),
        s.issued_at_ms.to_string().as_bytes(),
        s.expires_at_ms.to_string().as_bytes(),
        s.nonce.as_bytes(),
        s.signer_device_id.as_bytes(),
    ] {
        field(&mut out, x);
    }
    out
}

/// A flow's or a slot's name: 1 to 64 of `a-z`, `0-9`, `.`, `_`, `-`, starting with a letter or digit.
pub fn name_ok(name: &str) -> bool {
    crate::start_grant::kind_ok(name)
}

/// An id a statement names (`project_id`, a node or agent id): not empty, at most 512 bytes, without control characters.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}

fn binding_ok(b: &FlowRoleBinding) -> bool {
    name_ok(&b.slot)
        && match &b.to {
            Some(flow_role_binding::To::Role(r)) => role_word(*r).is_some(),
            Some(flow_role_binding::To::Agent(a)) => {
                id_ok(&a.node_id) && id_ok(&a.agent_id) && a.first_run_id.len() == 16
            }
            None => false,
        }
}

/// Why a statement's shape refuses it before any signature is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowShape {
    /// A name or project that is not one, an empty or oversized flow, a hash not of 32 bytes, bindings unsorted, repeated or unbound,
    /// a budget past its caps, no team version, or a lifetime past [`MAX_FLOW_MS`] (`protocol.invalid_message` `field` `flow`).
    Invalid,
    /// Past its expiry at `now_ms` (`flow.not_enabled`).
    Expired,
    /// No signer, a nonce that is not 32 lowercase hex characters, a signature not of 64 bytes, or signed outside [`ISSUE_WINDOW_MS`] of
    /// `now_ms` (`approval.signature_invalid` `approval_id` `flow`).
    Signature,
}

/// The rules the writer and a node hold a statement to as they take it, before they hash the flow and check the owner's signature.
pub fn shape(s: &FlowStatement, now_ms: u64) -> Result<(), FlowShape> {
    let bindings_ok = s.bindings.len() <= MAX_BINDINGS
        && s.bindings.iter().all(binding_ok)
        && s.bindings
            .windows(2)
            .all(|w| w[0].slot.as_bytes() < w[1].slot.as_bytes());
    let budget_ok = s.budget.as_ref().is_none_or(|b| {
        b.tasks <= TASKS_CAP
            && b.steps_per_task <= STEPS_PER_TASK_CAP
            && b.checks_per_hour <= CHECKS_PER_HOUR_CAP
    });
    let lifetime_ok =
        s.expires_at_ms > s.issued_at_ms && s.expires_at_ms - s.issued_at_ms <= MAX_FLOW_MS;
    if !(id_ok(&s.project_id)
        && name_ok(&s.name)
        && !s.flow.is_empty()
        && s.flow.len() <= MAX_FLOW_BYTES
        && s.flow_sha256.len() == 32
        && bindings_ok
        && budget_ok
        && s.team_version > 0
        && lifetime_ok)
    {
        return Err(FlowShape::Invalid);
    }
    if s.expires_at_ms <= now_ms {
        return Err(FlowShape::Expired);
    }
    let device = s.signer_device_id.as_str();
    if device.is_empty()
        || device.len() > 4096
        || device.contains('\0')
        || !nonce_ok(&s.nonce)
        || s.signature.len() != 64
        || s.issued_at_ms.abs_diff(now_ms) > ISSUE_WINDOW_MS
    {
        return Err(FlowShape::Signature);
    }
    Ok(())
}
