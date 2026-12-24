//! ADR-0153: authorize the owner and any claimed Preview source before routing reviewed input.

use super::*;
use agora_protocol::bound_prompt::{status_bytes, submit_bytes};
use agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1;
use ring::digest::{digest, SHA256};

pub(super) struct Verified {
    pub action: String,
    pub source: Option<v1::PreviewPromptSource>,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn forbidden() -> Error {
    Error::new(ErrorCode::AuthForbidden).with("action", BOUND_PREVIEW_FEEDBACK_V1)
}

fn bad_signature() -> Error {
    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", BOUND_PREVIEW_FEEDBACK_V1)
}

fn bounded(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

pub(super) fn check(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
    now: u64,
) -> Result<Option<Verified>, Error> {
    use v1::command_request::Command::{AgentPromptBound, AgentPromptBoundStatus};
    let (a, agent, run, input, source) = match &req.command {
        Some(AgentPromptBound(r)) => (
            &r.authorization,
            &r.agent_id,
            &r.expected_run_id,
            &r.input_id,
            r.source.as_ref(),
        ),
        Some(AgentPromptBoundStatus(r)) => (
            &r.authorization,
            &r.agent_id,
            &r.expected_run_id,
            &r.input_id,
            None,
        ),
        _ => return Ok(None),
    };
    if who.role != crate::users::Role::Owner || who.projects.is_some() {
        return Err(forbidden());
    }
    if !bounded(&req.target_node, 128)
        || !bounded(agent, 256)
        || run.len() != 16
        || input.len() != 16
    {
        return Err(invalid("destination"));
    }
    let a = a.as_ref().ok_or_else(bad_signature)?;
    if !bounded(&a.device_id, 256)
        || a.signature.len() != 64
        || a.nonce.len() != 32
        || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
        || a.expires_at_ms <= now
        || a.expires_at_ms > now.saturating_add(5 * 60 * 1000)
    {
        return Err(bad_signature());
    }
    if source
        .is_some_and(|source| !bounded(&source.node_id, 128) || !bounded(&source.forward_id, 64))
    {
        return Err(invalid("source"));
    }
    let message = match &req.command {
        Some(AgentPromptBound(r)) => {
            if r.text.len() > 64 * 1024
                || r.text.trim().is_empty()
                || r.text
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t')
            {
                return Err(invalid("text"));
            }
            if a.nonce != hex(input) {
                return Err(bad_signature());
            }
            let digest: [u8; 32] = digest(&SHA256, r.text.as_bytes())
                .as_ref()
                .try_into()
                .map_err(|_| bad_signature())?;
            submit_bytes(&req.target_node, r, &digest)
        }
        Some(AgentPromptBoundStatus(r)) => status_bytes(&req.target_node, r),
        _ => None,
    }
    .ok_or_else(bad_signature)?;
    // The hub checks the user's live device, while the destination node checks its independent trust and signed policy.
    let key = crate::devices::Devices::new(hub.store()).trusted_key_of(&who.user, &a.device_id)?;
    if !crate::devices::verifies(&key, &message, &a.signature) {
        return Err(bad_signature());
    }
    if !hub.has_agent(&req.target_node, agent) {
        return Err(Error::new(ErrorCode::AgentNotFound).with("agent_id", agent.as_str()));
    }
    if let Some(source) = source {
        let forward = hub
            .previews()
            .forward(&source.node_id, &source.forward_id)
            .filter(|forward| forward.ends_ms > now)
            .ok_or_else(|| {
                Error::new(ErrorCode::PreviewUnknown).with("forward_id", source.forward_id.as_str())
            })?;
        if forward.creator != a.device_id {
            return Err(forbidden());
        }
    }
    // Like counted terminal inputs, add bounded identifiers to the hashed action field. The preview forward is a separate
    // audit column. There is no new audit format and no reviewed text (or digest) is retained here.
    let action = format!(
        "{}[run_id={},input_id={}{}]",
        crate::dispatch::command_name(req),
        hex(run),
        hex(input),
        source.map_or_else(String::new, |source| format!(
            ",source_node_hex={}",
            hex(source.node_id.as_bytes())
        ))
    );
    Ok(Some(Verified {
        action,
        source: source.cloned(),
    }))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::devices::{register_message, Devices};
    use crate::users::{Access, Role};
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    fn owner() -> Access {
        Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: "fixture".into(),
            session_key: None,
        }
    }

    fn hub() -> Hub {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let support = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = crate::session::NodeSession::new(hub.store(), "target", &support);
        session
            .hello(
                &v1::Hello {
                    role: v1::Role::Node.into(),
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        for (i, body) in [
            v1::event::Body::NodeOnline(v1::NodeOnline {
                node_id: "target".into(),
                ..Default::default()
            }),
            v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: "target".into(),
                run_id: vec![1; 16],
                ..Default::default()
            }),
        ]
        .into_iter()
        .enumerate()
        {
            hub.ingest(
                &mut session,
                &v1::Event {
                    producer_id: "target".into(),
                    seq: i as u64 + 1,
                    body: Some(body),
                    ..Default::default()
                }
                .encode_to_vec(),
            )
            .unwrap();
        }
        hub
    }

    #[test]
    fn only_a_current_owner_can_route_bound_commands() {
        let mut request = v1::CommandRequest {
            target_node: "target".into(),
            ..Default::default()
        };
        for body in [
            command_request::Command::AgentPromptBound(v1::AgentPromptBound::default()),
            command_request::Command::AgentPromptBoundStatus(v1::AgentPromptBoundStatus::default()),
        ] {
            request.command = Some(body);
            assert_eq!(
                crate::dispatch::route(&owner(), None, &request),
                crate::dispatch::Route::Forward
            );
            for role in [Role::Member, Role::Viewer] {
                assert!(matches!(
                    crate::dispatch::route(&Access { role, ..owner() }, None, &request),
                    crate::dispatch::Route::Forbidden { .. }
                ));
            }
            assert!(matches!(
                crate::dispatch::route(
                    &Access {
                        projects: Some(Default::default()),
                        ..owner()
                    },
                    None,
                    &request
                ),
                crate::dispatch::Route::Forbidden { .. }
            ));
        }
    }

    #[test]
    fn only_an_unscoped_owner_is_offered_the_window_capability() {
        let offered = |access: &Access| {
            super::super::client::client_welcome(access, 0)
                .capabilities
                .iter()
                .any(|capability| capability == BOUND_PREVIEW_FEEDBACK_V1)
        };
        assert!(offered(&owner()));
        for role in [Role::Member, Role::Viewer] {
            assert!(!offered(&Access { role, ..owner() }));
        }
        assert!(!offered(&Access {
            projects: Some(Default::default()),
            ..owner()
        }));
    }

    #[test]
    fn verifies_the_signed_forward_owner_and_uses_only_bound_identifiers_in_audit() {
        let hub = hub();
        let now = now_ms();
        let rng = SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let material = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(alg, material.as_ref(), &rng).unwrap();
        let sign = |bytes: &[u8]| key.sign(&rng, bytes).unwrap().as_ref().to_vec();
        let public_key = key.public_key().as_ref().to_vec();
        Devices::new(hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: "d".into(),
                    name: "Fixture device".into(),
                    signature: sign(&register_message("d", "Fixture device", &public_key, now)),
                    public_key,
                    signed_at_ms: now,
                },
                now,
            )
            .unwrap();
        let add_forward = |forward: &str, creator: &str, ends| {
            hub.previews().changed(
                "source",
                &v1::PreviewForward {
                    forward_id: forward.into(),
                    creator: creator.into(),
                    port: 5173,
                    expires_at_ms: ends,
                    state: v1::PreviewState::Open.into(),
                    ..Default::default()
                },
            )
        };
        add_forward("ours", "d", now + 60_000);
        add_forward("another", "different-device", now + 60_000);
        add_forward("expired", "d", now.saturating_sub(100));

        let make = |forward: &str| {
            let text = "Private synthetic feedback";
            let mut command = v1::AgentPromptBound {
                agent_id: "a".into(),
                expected_run_id: vec![1; 16],
                input_id: vec![2; 16],
                text: text.into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: "d".into(),
                    nonce: hex(&[2; 16]),
                    expires_at_ms: now + 60_000,
                    signature: Vec::new(),
                }),
                source: Some(v1::PreviewPromptSource {
                    node_id: "source".into(),
                    forward_id: forward.into(),
                }),
            };
            let digest = digest(&SHA256, text.as_bytes())
                .as_ref()
                .try_into()
                .unwrap();
            let message = submit_bytes("target", &command, &digest).unwrap();
            command.authorization.as_mut().unwrap().signature = sign(&message);
            v1::CommandRequest {
                target_node: "target".into(),
                command: Some(command_request::Command::AgentPromptBound(command)),
                ..Default::default()
            }
        };
        let request = make("ours");
        let verified = check(&hub, &owner(), &request, now).unwrap().unwrap();
        assert_eq!(verified.source.unwrap().forward_id, "ours");
        assert!(verified.action.contains("run_id=01010101"));
        assert!(verified.action.contains("input_id=02020202"));
        assert!(!verified.action.contains("Private synthetic feedback"));
        for (forward, code) in [
            ("another", ErrorCode::AuthForbidden),
            ("expired", ErrorCode::PreviewUnknown),
        ] {
            assert_eq!(
                check(&hub, &owner(), &make(forward), now)
                    .err()
                    .unwrap()
                    .code,
                code
            );
        }
        let mut tampered = request;
        if let Some(command_request::Command::AgentPromptBound(command)) = &mut tampered.command {
            command.text.push('!');
        }
        assert_eq!(
            check(&hub, &owner(), &tampered, now).err().unwrap().code,
            ErrorCode::ApprovalSignatureInvalid
        );
    }

    #[test]
    fn snapshot_keeps_the_live_run_and_a_replaced_link_cannot_advertise_for_its_successor() {
        let hub = hub();
        let snapshot = super::super::client::snapshot_of(&hub.view().0, 0);
        assert_eq!(snapshot.agents[0].run_id, vec![1; 16]);
        let (_old, _old_requests) = hub
            .router()
            .register_with_capabilities("target", vec![BOUND_PREVIEW_FEEDBACK_V1.into()]);
        let (_new, _new_requests) = hub.router().register_with_capabilities("target", vec![]);
        let request = v1::CommandRequest {
            target_node: "target".into(),
            command: Some(command_request::Command::AgentPromptBoundStatus(
                v1::AgentPromptBoundStatus::default(),
            )),
            ..Default::default()
        };
        assert_eq!(
            hub.router().send("target", request).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
    }
}
