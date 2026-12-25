//! ADR-0153: verify a reviewed input at the node control boundary, including the direct socket.

use super::bound_receipts::{Admission, Binding, Key, Nonce};
use super::*;
use agora_protocol::bound_prompt::{status_bytes, submit_bytes};
use ring::digest::{digest, SHA256};

pub(super) use agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1 as CAPABILITY;
const MAX_TEXT: usize = 64 * 1024;

pub(super) fn signature_invalid() -> Error {
    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", CAPABILITY)
}

pub(super) fn capability_missing() -> Error {
    Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", CAPABILITY)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

fn identity(agent: &str, run: &[u8], input: &[u8]) -> Result<(), Error> {
    if !valid_id(agent) {
        return Err(invalid("agent_id"));
    }
    if run.len() != 16 {
        return Err(invalid("expected_run_id"));
    }
    if input.len() != 16 {
        return Err(invalid("input_id"));
    }
    Ok(())
}

pub(super) fn valid_text(text: &str) -> bool {
    text.len() <= MAX_TEXT
        && !text.trim().is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}

pub(super) fn authenticate_submit(
    ctx: &ControlContext,
    request: &v1::AgentPromptBound,
    now: u64,
) -> Result<[u8; 32], Error> {
    let a = request
        .authorization
        .as_ref()
        .ok_or_else(signature_invalid)?;
    identity(
        &request.agent_id,
        &request.expected_run_id,
        &request.input_id,
    )?;
    if a.nonce != crate::device_trust::hex(&request.input_id) {
        return Err(signature_invalid());
    }
    if !valid_text(&request.text) {
        return Err(invalid("text"));
    }
    if request
        .source
        .as_ref()
        .is_some_and(|source| !valid_id(&source.node_id) || !valid_id(&source.forward_id))
    {
        return Err(invalid("source"));
    }
    let text_digest: [u8; 32] = digest(&SHA256, request.text.as_bytes())
        .as_ref()
        .try_into()
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", CAPABILITY))?;
    let message =
        submit_bytes(&ctx.node_id, request, &text_digest).ok_or_else(signature_invalid)?;
    ctx.local_review_grants
        .as_ref()
        .ok_or_else(capability_missing)?
        .verify_bound_action(a, &message, now)?;
    Ok(text_digest)
}

pub(super) fn authenticate_status(
    ctx: &ControlContext,
    request: &v1::AgentPromptBoundStatus,
    now: u64,
) -> Result<(), Error> {
    let a = request
        .authorization
        .as_ref()
        .ok_or_else(signature_invalid)?;
    identity(
        &request.agent_id,
        &request.expected_run_id,
        &request.input_id,
    )?;
    let message = status_bytes(&ctx.node_id, request).ok_or_else(signature_invalid)?;
    ctx.local_review_grants
        .as_ref()
        .ok_or_else(capability_missing)?
        .verify_bound_action(a, &message, now)
}

fn receipt(value: v1::AgentPromptBoundReceipt) -> v1::CommandOk {
    v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentPromptBound(value)),
    }
}

fn unconfirmed(key: &Key, agent: &AgentId, run: [u8; 16]) -> v1::CommandOk {
    receipt(v1::AgentPromptBoundReceipt {
        input_id: key.input.to_vec(),
        agent_id: agent.as_str().into(),
        run_id: run.to_vec(),
        state: v1::agent_prompt_bound_receipt::State::Unconfirmed.into(),
        error: Some(Error::new(ErrorCode::AgentInputUnknown).to_info()),
        queue_len: 0,
    })
}

pub(super) fn execute(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    let now = crate::grants::now_ms();
    match cmd {
        Cmd::AgentPromptBound(request) => submit(ctx, cmd, request, now),
        Cmd::AgentPromptBoundStatus(request) => status(ctx, request, now),
        _ => Err(invalid("command")),
    }
}

fn submit(
    ctx: &ControlContext,
    cmd: &Cmd,
    request: &v1::AgentPromptBound,
    now: u64,
) -> Result<v1::CommandOk, Error> {
    // The per-action signature is unconditional, even when the ordinary agent input gate would admit a grant.
    let digest = authenticate_submit(ctx, request, now)?;
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(capability_missing)?;
    grants.gate(cmd, now)?;
    let auth = request
        .authorization
        .as_ref()
        .ok_or_else(signature_invalid)?;
    let run = request
        .expected_run_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("expected_run_id"))?;
    let key = Key {
        device: auth.device_id.clone(),
        input: request
            .input_id
            .as_slice()
            .try_into()
            .map_err(|_| invalid("input_id"))?,
    };
    let agent = AgentId::new(request.agent_id.as_str());
    let binding = Binding {
        agent: agent.clone(),
        run,
        digest,
        source: request.source.clone(),
        deadline: auth.expires_at_ms,
    };
    if let Some(existing) = ctx.bound_receipts.retry(&key, &binding, now)? {
        return Ok(receipt(existing));
    }
    if grants.bound_nonce_used(&auth.device_id, &auth.nonce, now)? {
        // A concurrent first submission may have installed the matching receipt while we checked the durable nonce.
        return Ok(ctx
            .bound_receipts
            .retry(&key, &binding, now)?
            .map_or_else(|| unconfirmed(&key, &agent, run), receipt));
    }
    super::pausing::takes_prompt(ctx, &request.agent_id)?;
    let target = super::bound_delivery::Target::capture(&ctx.sup(), &agent, run, &request.text)?;
    let shared = ctx.me().ok_or_else(capability_missing)?;
    match ctx.bound_receipts.reserve(key.clone(), binding, now, || {
        match grants.spend_bound_submit(auth, now) {
            Ok(true) => Nonce::Spent,
            Ok(false) => Nonce::Used,
            Err(_) => Nonce::Unavailable,
        }
    })? {
        Admission::Existing(existing) => Ok(receipt(existing)),
        Admission::Lost => Ok(unconfirmed(&key, &agent, run)),
        Admission::New(queued, ticket) => {
            grants.renew_bound_use(auth);
            super::bound_delivery::schedule(shared, ticket, request.clone(), run, target);
            Ok(receipt(queued))
        }
    }
}

fn status(
    ctx: &ControlContext,
    request: &v1::AgentPromptBoundStatus,
    now: u64,
) -> Result<v1::CommandOk, Error> {
    authenticate_status(ctx, request, now)?;
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(capability_missing)?;
    let auth = request
        .authorization
        .as_ref()
        .ok_or_else(signature_invalid)?;
    let input: [u8; 16] = request
        .input_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("input_id"))?;
    let run = request
        .expected_run_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("expected_run_id"))?;
    let nonce = crate::device_trust::hex(&input);
    if auth.nonce.eq_ignore_ascii_case(&nonce) || !grants.spend_bound_status(auth, now)? {
        return Err(signature_invalid());
    }
    grants.renew_bound_use(auth);
    let key = Key {
        device: auth.device_id.clone(),
        input,
    };
    let agent = AgentId::new(request.agent_id.as_str());
    if let Some(existing) = ctx.bound_receipts.read(&key, &agent, run, now)? {
        return Ok(receipt(existing));
    }
    if grants.bound_nonce_used(&key.device, &nonce, now)? {
        return Ok(unconfirmed(&key, &agent, run));
    }
    Err(Error::new(ErrorCode::AgentInputUnknown))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::approvals::{NodeApprovals, Verifier};
    use crate::grants::{Grants, SignedCommands};
    use ring::rand::SystemRandom;
    use ring::signature::{
        EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED,
        ECDSA_P256_SHA256_FIXED_SIGNING,
    };

    pub(super) struct DeviceKey(pub(super) Vec<u8>);

    impl Verifier for DeviceKey {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "fixture-device"
                && UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &self.0)
                    .verify(message, signature)
                    .is_ok()
        }
    }

    #[test]
    fn local_reviewed_input_needs_its_own_signature_even_with_an_admitting_grant() {
        let now = crate::grants::now_ms();
        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref(), &rng).unwrap();
        let sign = |bytes: &[u8]| key.sign(&rng, bytes).unwrap().as_ref().to_vec();
        let node = "fixture-node";
        let agent = "fixture-agent";
        let approvals = Arc::new(NodeApprovals::new(
            node,
            Box::new(DeviceKey(key.public_key().as_ref().to_vec())),
        ));
        let commands = vec!["agent.prompt".to_string()];
        let scope = format!("agent:{agent}");
        let expires_at_ms = now + 60_000;
        let grant = v1::GrantCreate {
            grant_id: "fixture-grant".into(),
            scope: scope.clone(),
            commands: commands.clone(),
            signer_device_id: "fixture-device".into(),
            expires_at_ms,
            signature: sign(&crate::grants::signed_message(
                node,
                "fixture-grant",
                &scope,
                &commands,
                expires_at_ms,
            )),
        };
        let grants = Arc::new(Grants::new(
            node,
            Arc::clone(&approvals),
            SignedCommands(commands),
        ));
        grants.create(&grant, now).unwrap();
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new(node),
                    restart: Default::default(),
                    terminal: Default::default(),
                    limits: Default::default(),
                },
            ))),
            Vec::new(),
            std::env::temp_dir().join("agora-bound-auth-fixture"),
            node.into(),
            None,
            None,
            Some(approvals),
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_local_review_grants(Arc::clone(&grants));
        let run = |request: &v1::AgentPromptBound| {
            let cmd = Cmd::AgentPromptBound(request.clone());
            assert!(
                grants.gate(&cmd, now).is_ok(),
                "an exact agent.prompt grant admits this operation"
            );
            super::super::execute::execute(&ctx, &cmd).unwrap_err().code
        };
        let mut request = v1::AgentPromptBound {
            agent_id: agent.into(),
            expected_run_id: vec![1; 16],
            input_id: vec![2; 16],
            text: "Synthetic reviewed feedback\n\tKeep this layout.".into(),
            ..Default::default()
        };
        assert_eq!(run(&request), ErrorCode::ApprovalSignatureInvalid);
        request.authorization = Some(v1::DirectoryAuthorization {
            device_id: "fixture-device".into(),
            nonce: crate::device_trust::hex(&request.input_id),
            expires_at_ms,
            signature: vec![0; 64],
        });
        assert_eq!(run(&request), ErrorCode::ApprovalSignatureInvalid);
        let text_digest = digest(&SHA256, request.text.as_bytes())
            .as_ref()
            .try_into()
            .unwrap();
        let bytes = submit_bytes(node, &request, &text_digest).unwrap();
        request.authorization.as_mut().unwrap().signature = sign(&bytes);
        assert!(authenticate_submit(&ctx, &request, now).is_ok());
        request.text.push('!');
        assert_eq!(run(&request), ErrorCode::ApprovalSignatureInvalid);
    }

    /// follow-ups.md (agent-113's N1 on t-3542): a status read whose nonce the spend refuses (a replay) is refused, and it renews
    /// nothing, as every other refused signed request; one the spend accepts renews the device's trust (ADR-0061).
    #[test]
    fn a_status_replay_the_spend_refuses_renews_no_device_trust() {
        use crate::approvals::{P256Verifier, TRUSTED_DEVICES_FILE};
        use crate::device_trust::{confirm, endorse_message, read_entries, DeviceTrust};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = || {
            let material = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
            EcdsaKeyPair::from_pkcs8(algorithm, material.as_ref(), &rng).unwrap()
        };
        let (owner, device) = (key(), key());
        let sign =
            |key: &EcdsaKeyPair, bytes: &[u8]| key.sign(&rng, bytes).unwrap().as_ref().to_vec();
        let mut random = [0; 8];
        getrandom::getrandom(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "agora-bound-status-replay-{}",
            crate::device_trust::hex(&random)
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join(TRUSTED_DEVICES_FILE);
        confirm(&file, "fixture-owner", owner.public_key().as_ref(), true).unwrap();
        let node = "fixture-node";
        let id = "fixture-browser";
        let now = crate::grants::now_ms();
        let trust = Arc::new(DeviceTrust::new(node, &file));
        let original_expiry = now + 24 * 60 * 60 * 1000;
        let mut endorsement = v1::DeviceEndorsement {
            device_id: id.into(),
            name: "Fixture browser".into(),
            public_key: device.public_key().as_ref().to_vec(),
            endorser_device_id: "fixture-owner".into(),
            issued_at_ms: now,
            expires_at_ms: original_expiry,
            ..Default::default()
        };
        endorsement.signature = sign(&owner, &endorse_message(&endorsement));
        trust.endorse(&endorsement, now).unwrap();
        let approvals = Arc::new(NodeApprovals::new(
            node,
            Box::new(P256Verifier::load(&file).0),
        ));
        approvals.follow_trust_file(&file);
        approvals.set_device_trust(trust);
        let grants = Arc::new(Grants::new(
            node,
            Arc::clone(&approvals),
            SignedCommands(Vec::new()),
        ));
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new(node),
                    restart: Default::default(),
                    terminal: Default::default(),
                    limits: Default::default(),
                },
            ))),
            Vec::new(),
            root.join("control"),
            node.into(),
            None,
            None,
            Some(approvals),
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_local_review_grants(Arc::clone(&grants));
        let expires = || {
            read_entries(&file)
                .0
                .into_iter()
                .find(|entry| entry.id == id)
                .unwrap()
                .expires_ms
                .unwrap()
        };
        let read = |nonce: &str| {
            let mut request = v1::AgentPromptBoundStatus {
                agent_id: "fixture-agent".into(),
                expected_run_id: vec![1; 16],
                input_id: vec![2; 16],
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: id.into(),
                    nonce: nonce.into(),
                    expires_at_ms: now + 60_000,
                    signature: Vec::new(),
                }),
            };
            let bytes = status_bytes(node, &request).unwrap();
            request.authorization.as_mut().unwrap().signature = sign(&device, &bytes);
            request
        };

        // The same signed read again: its nonce was spent by the first one.
        let replay = read(&"a".repeat(32));
        assert!(grants
            .spend_bound_status(replay.authorization.as_ref().unwrap(), now)
            .unwrap());
        assert_eq!(
            status(&ctx, &replay, now).unwrap_err().code,
            ErrorCode::ApprovalSignatureInvalid
        );
        assert_eq!(
            expires(),
            original_expiry,
            "a refused replay renewed the device's trust"
        );

        // Control: a read the spend accepts is a use (no such input is known, which is its answer).
        assert_eq!(
            status(&ctx, &read(&"b".repeat(32)), now).unwrap_err().code,
            ErrorCode::AgentInputUnknown
        );
        assert!(expires() > original_expiry);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bound_text_refuses_controls_without_normalizing_input() {
        assert!(valid_text("line one\n\tsecond line"));
        for text in [
            "",
            " \n\t\u{2003}",
            "bad\rtext",
            "bad\u{1b}text",
            "bad\u{7f}text",
            "bad\u{85}text",
            "bad\u{9f}text",
        ] {
            assert!(!valid_text(text));
        }
        assert!(valid_text(&"ß".repeat(MAX_TEXT / 2)));
        assert!(!valid_text(&"ß".repeat(MAX_TEXT / 2 + 1)));
    }
}

#[cfg(all(test, any(unix, windows)))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "bound_prompt/tests.rs"]
mod terminal_tests;
