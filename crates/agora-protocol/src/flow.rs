//! ADR-0169 (t-6001): the bytes the project's owner signs to enable a flow (`agora-flow-enable-v1`, and from Amendment D
//! `agora-flow-enable-v2`), and the statement's own rules. One place for the writer, the node and the window's vectors
//! (`schema/fixtures/signing/flow-enable-v1.json`, `flow-enable-v2.json`). Pure: no hashing, no I/O; a checker hashes `flow` itself and
//! compares it with `flow_sha256`.

use crate::signing::{field, nonce_ok};
use crate::v1::{flow_role_binding, FlowBudget, FlowRoleBinding, FlowStatement, TeamRole};

const DOMAIN: &[u8] = b"agora-flow-enable-v1\0";
const DOMAIN_V2: &[u8] = b"agora-flow-enable-v2\0";

/// ADR-0169 Amendment D (t-11088): the most flows one project keeps in force at once.
pub const MAX_FLOWS_IN_FORCE: usize = 8;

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
    signed_in(DOMAIN, s)
}

/// ADR-0169 Amendment D (t-11088): the signed bytes under `agora-flow-enable-v2`: [`message_of`]'s fields after the v2 domain, then
/// `F(hex replaces_flow_sha256)` (`F("")` when it is empty: the flow is added beside the ones in force). A device signs these only for
/// a writer that agreed `flow.many.v1`.
pub fn message_v2_of(s: &FlowStatement) -> Vec<u8> {
    let mut out = signed_in(DOMAIN_V2, s);
    field(&mut out, hex(&s.replaces_flow_sha256).as_bytes());
    out
}

/// ADR-0169 Amendment D: what an enable statement does to the project's flows in force, as the domain its signature holds in says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enables {
    /// Signed under `agora-flow-enable-v1` with `replaces_flow_sha256` empty: it replaces every flow in force for the project.
    ReplacesAll,
    /// Signed under `agora-flow-enable-v2` with `replaces_flow_sha256` empty: added beside the flows in force.
    AddsBeside,
    /// Signed under `agora-flow-enable-v2`, naming the `flow_sha256` of the flow in force it replaces.
    Replaces([u8; 32]),
}

/// The meaning of a statement whose shape held ([`shape`]), taken from the signature: `verifies` says whether the signature holds over
/// the bytes it is given. The v2 bytes are tried first; the v1 bytes only when `replaces_flow_sha256` is empty, since no v1 signer sets
/// it (a v1 signature beside a replaced hash means the hash was added after signing: refused, so no unsigned hash is ever kept or shown
/// as the owner's). Each domain gives one meaning, and a signature cannot hold in both. `None`: refused as a bad signature. A v2
/// replacement stripped of its hash, or an addition given a hash, signs other v2 bytes and holds in neither.
pub fn enables(s: &FlowStatement, mut verifies: impl FnMut(&[u8]) -> bool) -> Option<Enables> {
    let v2 = match s.replaces_flow_sha256.len() {
        0 => Some(Enables::AddsBeside),
        32 => <[u8; 32]>::try_from(s.replaces_flow_sha256.as_slice())
            .ok()
            .map(Enables::Replaces),
        _ => None,
    };
    if let Some(meaning) = v2 {
        if verifies(&message_v2_of(s)) {
            return Some(meaning);
        }
    }
    (s.replaces_flow_sha256.is_empty() && verifies(&message_of(s))).then_some(Enables::ReplacesAll)
}

fn signed_in(domain: &[u8], s: &FlowStatement) -> Vec<u8> {
    let mut bindings = Vec::new();
    for b in &s.bindings {
        let mut one = Vec::new();
        binding_bytes(&mut one, b);
        field(&mut bindings, &one);
    }
    let (tasks, steps, checks) = budget_of(s.budget.as_ref());
    let mut out = domain.to_vec();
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
    /// A name or project that is not one, an empty or oversized flow, a hash not of 32 bytes, a `replaces_flow_sha256` neither empty
    /// nor of 32 bytes, bindings unsorted, repeated or unbound, a budget past its caps, no team version, or a lifetime past
    /// [`MAX_FLOW_MS`] (`protocol.invalid_message` `field` `flow`).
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
        && matches!(s.replaces_flow_sha256.len(), 0 | 32)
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

/// ADR-0185. Domain separation means stripping the specialist pins never
/// produces a signed legacy statement. The inner message includes the exact
/// project, agent identities, flow digest, budget, lifetime and team version.
pub fn specialist_message(
    enable: &crate::v1::SpecialistFlowEnable,
    now_ms: u64,
) -> Result<Vec<u8>, FlowShape> {
    let statement = enable.statement.as_ref().ok_or(FlowShape::Invalid)?;
    shape(statement, now_ms)?;
    if enable.expected_team_version.checked_add(1) != Some(statement.team_version)
        || enable.pins.is_empty()
        || enable.pins.len() > statement.bindings.len()
        || !enable.pins.windows(2).all(|w| w[0].slot < w[1].slot)
    {
        return Err(FlowShape::Invalid);
    }
    let mut out = b"agora-flow-specialists-v1\0".to_vec();
    field(&mut out, &message_of(statement));
    for pin in &enable.pins {
        let role = pin.role.as_ref().ok_or(FlowShape::Invalid)?;
        if role.id == 0
            || role.id > role.revision
            || role.revision > enable.expected_team_version
            || pin.run_id.len() != 16
            || !statement.bindings.iter().any(|b| {
                b.slot == pin.slot && matches!(b.to, Some(flow_role_binding::To::Agent(_)))
            })
        {
            return Err(FlowShape::Invalid);
        }
        field(&mut out, pin.slot.as_bytes());
        field(&mut out, role.id.to_string().as_bytes());
        field(&mut out, role.revision.to_string().as_bytes());
        field(&mut out, &pin.run_id);
    }
    Ok(out)
}

const SPECIALIST_RECORD_PREFIX: &[u8] = &[0, 1];

/// Local storage only (ADR-0185). Tag zero is invalid protobuf, so a reader
/// expecting a legacy FlowStatement cannot execute a stripped specialist flow.
/// Store the complete verified enable including the signature and pins.
pub fn specialist_record(enable: &crate::v1::SpecialistFlowEnable) -> Vec<u8> {
    use prost::Message;
    let mut record = Vec::with_capacity(SPECIALIST_RECORD_PREFIX.len() + enable.encoded_len());
    record.extend_from_slice(SPECIALIST_RECORD_PREFIX);
    enable.encode_raw(&mut record);
    record
}

/// The two local formats for a flow. Preserve the signed envelope for a pinned flow.
#[derive(Debug, PartialEq)]
pub enum StoredFlow {
    Ordinary(FlowStatement),
    Specialist(crate::v1::SpecialistFlowEnable),
}

impl StoredFlow {
    /// The flow statement a record carries, for readers that only display it (name, digest, bindings). It does not say which domain
    /// signed it: a specialist's statement is signed in the specialist domain, so never verify it as an ordinary one.
    pub fn statement(&self) -> &FlowStatement {
        match self {
            StoredFlow::Ordinary(s) => s,
            StoredFlow::Specialist(e) => e.statement.as_ref().unwrap_or(&NO_STATEMENT),
        }
    }
}

static NO_STATEMENT: FlowStatement = FlowStatement {
    project_id: String::new(),
    name: String::new(),
    flow: Vec::new(),
    flow_sha256: Vec::new(),
    bindings: Vec::new(),
    budget: None,
    include_skip_permissions: false,
    team_version: 0,
    issued_at_ms: 0,
    expires_at_ms: 0,
    nonce: String::new(),
    signer_device_id: String::new(),
    signature: Vec::new(),
    replaces_flow_sha256: Vec::new(),
};

/// Decode a local record without treating a specialist signature as an ordinary one.
/// Check its shape at issue time so a restart can still load an expired flow for
/// display. The writer must still verify the hash, signature and current validity.
/// On `None`, refuse the record and keep the previous flow. Never retry it
/// as an ordinary statement.
pub fn decode_record(record: &[u8]) -> Option<StoredFlow> {
    use prost::Message;
    // Same persisted statement bound as the board writers, including any prefix.
    if record.len() > MAX_FLOW_BYTES + 16 * 1024 {
        return None;
    }
    if let Some(payload) = record.strip_prefix(SPECIALIST_RECORD_PREFIX) {
        let enable = crate::v1::SpecialistFlowEnable::decode(payload).ok()?;
        specialist_message(&enable, enable.statement.as_ref()?.issued_at_ms).ok()?;
        // Never silently discard unknown fields or coalesce conflicting pins.
        if specialist_record(&enable) != record {
            return None;
        }
        Some(StoredFlow::Specialist(enable))
    } else {
        let statement = FlowStatement::decode(record).ok()?;
        shape(&statement, statement.issued_at_ms).ok()?;
        Some(StoredFlow::Ordinary(statement))
    }
}

/// What a kept flow record holds, for the readers that run or show the flow (ADR-0185 step 07): its statement, and the complete enable
/// when the flow is pinned. An ordinary record is read exactly as it always was (a plain decode, no other check); a pinned one (a zero
/// byte first) only through [`decode_record`]. `None`: a record neither way readable.
pub fn record_parts(
    record: &[u8],
) -> Option<(FlowStatement, Option<crate::v1::SpecialistFlowEnable>)> {
    use prost::Message;
    if record.first() == Some(&0) {
        return match decode_record(record)? {
            StoredFlow::Specialist(e) => Some((e.statement.clone()?, Some(e))),
            StoredFlow::Ordinary(_) => None,
        };
    }
    Some((FlowStatement::decode(record).ok()?, None))
}

/// The pins a kept flow record holds (none for an ordinary one or one that does not read).
pub fn record_pins(record: &[u8]) -> Vec<crate::v1::SpecialistFlowBinding> {
    record_parts(record)
        .and_then(|(_, e)| e)
        .map(|e| e.pins)
        .unwrap_or_default()
}

/// Whether a flow of the same digest kept as `new` is the flow kept as `old`, enabled again: both ordinary, or both pinned. Fresh pins
/// confirm the same flow (ADR-0185); whether its run may go on under them is the board's to say (`FlowRuntime::confirmed_by`). An
/// ordinary flow over a pinned one, or a pinned one over an ordinary one, is another flow.
pub fn same_flow(old: &[u8], new: &[u8]) -> bool {
    record_pins(old).is_empty() == record_pins(new).is_empty()
}

#[cfg(test)]
mod specialist_tests {
    use super::*;
    use prost::Message;

    #[test]
    fn an_ordinary_record_is_read_as_it_always_was_and_a_bad_pinned_one_not_at_all() {
        let statement = FlowStatement {
            name: "x".into(),
            signature: vec![1; 64],
            ..Default::default()
        };
        // Not even a statement `shape` would take: the ordinary reader is a plain decode, as it was before pinned flows.
        assert_eq!(
            record_parts(&statement.encode_to_vec()),
            Some((statement, None))
        );
        assert!(record_pins(&[]).is_empty());
        // A record that starts with a zero byte is a pinned one or nothing: never retried as an ordinary statement.
        assert_eq!(record_parts(&[0, 1, 2, 3]), None);
        assert_eq!(record_parts(&[0]), None);
    }

    #[test]
    fn a_specialist_record_is_never_a_legacy_statement() {
        let enable = crate::v1::SpecialistFlowEnable {
            expected_team_version: 3,
            statement: Some(FlowStatement {
                signature: vec![1; 64],
                ..Default::default()
            }),
            ..Default::default()
        };
        let record = specialist_record(&enable);
        assert!(FlowStatement::decode(record.as_slice()).is_err());
        assert_eq!(record.get(..2), Some([0, 1].as_slice()));
        assert_eq!(
            crate::v1::SpecialistFlowEnable::decode(&record[2..]).ok(),
            Some(enable)
        );
    }
}
