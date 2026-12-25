//! ADR-0210 section 8: a routed `AgentsPause` or `AgentsResume` runs only at a trusted device's signature over exactly it, for this
//! node, at most five minutes ahead, once; a device limited to some projects must name one of them.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
    limits::DeviceLimits,
};
use agora_protocol::pause::{pause_message, resume_message, PauseRequest};
use agora_protocol::v1::{self, command_request::Command as Cmd, AgentsPauseAfterRestart as After};
use agora_protocol::ErrorCode;
use ring::{
    digest::{digest, SHA256},
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const NONCE: &str = "00112233445566778899aabbccddeeff";
const NOW: u64 = 100_000;
const EXPIRES: u64 = 101_000;

type Change = fn(&mut v1::AgentsPause);

fn key() -> EcdsaKeyPair {
    let rng = SystemRandom::new();
    let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng).unwrap()
}

fn grants(node: &str, key: &EcdsaKeyPair) -> Grants {
    let mut v = P256Verifier::new();
    assert!(v.trust("browser", key.public_key().as_ref()));
    let approvals = Arc::new(NodeApprovals::new(node, Box::new(v)));
    Grants::new(node, approvals, SignedCommands::default())
}

fn auth(key: &EcdsaKeyPair, message: &[u8]) -> Option<v1::DirectoryAuthorization> {
    let signature = key.sign(&SystemRandom::new(), message).unwrap();
    Some(v1::DirectoryAuthorization {
        device_id: "browser".into(),
        nonce: NONCE.into(),
        expires_at_ms: EXPIRES,
        signature: signature.as_ref().to_vec(),
    })
}

fn sha(text: &str) -> [u8; 32] {
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .try_into()
        .unwrap()
}

fn asked() -> v1::AgentsPause {
    v1::AgentsPause {
        pause_id: "p-1".into(),
        project_id: "id:mine".into(),
        message: "Save your work.".into(),
        off_message: "Go on.".into(),
        wait_ms: 300_000,
        after_restart: After::Wait as i32,
        save_setting: false,
        authorization: None,
    }
}

/// `p`, signed as it is.
fn signed(key: &EcdsaKeyPair, mut p: v1::AgentsPause) -> v1::AgentsPause {
    let msg = pause_message(
        &PauseRequest {
            node_id: "node-a",
            pause_id: &p.pause_id,
            project_id: &p.project_id,
            message_sha256: &sha(&p.message),
            off_message_sha256: &sha(&p.off_message),
            wait_ms: p.wait_ms,
            after_restart: After::try_from(p.after_restart).unwrap(),
            save_setting: p.save_setting,
        },
        NONCE,
        EXPIRES,
    );
    p.authorization = auth(key, &msg);
    p
}

fn resume(key: &EcdsaKeyPair, pause: &str, project: &str) -> v1::AgentsResume {
    let msg = resume_message("node-a", pause, project, NONCE, EXPIRES);
    v1::AgentsResume {
        pause_id: pause.into(),
        project_id: project.into(),
        authorization: auth(key, &msg),
    }
}

fn refusal(g: &Grants, c: Cmd) -> ErrorCode {
    g.pause_action(&c, NOW).unwrap_err().code
}

#[test]
fn the_signature_binds_every_field_and_is_spent_once() {
    let key = key();
    let g = grants("node-a", &key);
    let whole = signed(&key, asked());
    let changes: [Change; 9] = [
        |p| p.pause_id = "p-2".into(),
        |p| p.project_id = String::new(),
        |p| p.message.push('!'),
        |p| p.off_message.push('!'),
        |p| p.wait_ms += 1,
        |p| p.after_restart = After::GoOn as i32,
        |p| p.after_restart = 9,
        |p| p.save_setting = true,
        |p| p.authorization = None,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut p = whole.clone();
        change(&mut p);
        let code = refusal(&g, Cmd::AgentsPause(p));
        assert_eq!(code, ErrorCode::ApprovalSignatureInvalid, "{i}");
    }
    g.pause_action(&Cmd::AgentsPause(whole.clone()), NOW)
        .unwrap();
    let again = refusal(&g, Cmd::AgentsPause(whole.clone()));
    assert_eq!(again, ErrorCode::ApprovalSignatureInvalid);

    // The one nonce cache: a Resume all with the nonce of the pause is refused too.
    let r = resume(&key, "p-1", "");
    let used = refusal(&g, Cmd::AgentsResume(r.clone()));
    assert_eq!(used, ErrorCode::ApprovalSignatureInvalid);
    let g = grants("node-a", &key);
    for (pause, project) in [("p-2", ""), ("", ""), ("p-1", "id:mine")] {
        let mut other = r.clone();
        (other.pause_id, other.project_id) = (pause.into(), project.into());
        let code = refusal(&g, Cmd::AgentsResume(other));
        assert_eq!(code, ErrorCode::ApprovalSignatureInvalid);
    }
    // A pause's signature is not a resume's.
    let mut swapped = r.clone();
    swapped.authorization = whole.authorization.clone();
    let code = refusal(&g, Cmd::AgentsResume(swapped));
    assert_eq!(code, ErrorCode::ApprovalSignatureInvalid);
    g.pause_action(&Cmd::AgentsResume(r), NOW).unwrap();

    let late = Cmd::AgentsPause(whole.clone());
    let expired = g.pause_action(&late, EXPIRES).unwrap_err().code;
    assert_eq!(expired, ErrorCode::ApprovalExpired);
    let elsewhere = refusal(&grants("node-b", &key), Cmd::AgentsPause(whole));
    assert_eq!(elsewhere, ErrorCode::ApprovalSignatureInvalid);
}

#[test]
fn a_request_no_node_carries_out_is_refused_and_its_nonce_stays() {
    let key = key();
    let g = grants("node-a", &key);
    let wrong: [(&str, Change); 9] = [
        ("pause_id", |p| p.pause_id = "a/b".into()),
        ("pause_id", |p| p.pause_id = "x".repeat(65)),
        ("message", |p| p.message = " \n".into()),
        ("message", |p| p.message = "x".repeat(4097)),
        ("off_message", |p| p.off_message = String::new()),
        ("wait_ms", |p| p.wait_ms = 0),
        ("wait_ms", |p| p.wait_ms = 7_200_001),
        ("wait_ms", |p| p.wait_ms = u64::MAX),
        ("after_restart", |p| {
            (p.after_restart, p.save_setting) = (0, true);
        }),
    ];
    for (field, change) in wrong {
        let mut p = asked();
        change(&mut p);
        let e = g
            .pause_action(&Cmd::AgentsPause(signed(&key, p)), NOW)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage, "{field}");
        let said = e.params.get("field");
        assert_eq!(said, Some(&agora_protocol::ParamValue::Str(field.into())));
    }
    // Each of them had the same nonce.
    let mut p = asked();
    (p.wait_ms, p.after_restart) = (7_200_000, After::Unspecified as i32);
    g.pause_action(&Cmd::AgentsPause(signed(&key, p)), NOW)
        .unwrap();
}

#[test]
fn a_limited_device_pauses_and_resumes_its_own_projects_only() {
    let key = key();
    let limited = || {
        let own = BTreeSet::from(["id:mine".into()]);
        let limits = DeviceLimits::new(BTreeMap::from([("browser".into(), own)]));
        grants("node-a", &key).with_limits(Arc::new(limits))
    };
    let g = limited();
    for project in ["", "id:other"] {
        let mut p = asked();
        p.project_id = project.into();
        let code = refusal(&g, Cmd::AgentsPause(signed(&key, p)));
        assert_eq!(code, ErrorCode::AuthForbidden);
        // Also of a pause it could name: whose agents wait in it, it is not told.
        let code = refusal(&g, Cmd::AgentsResume(resume(&key, "p-1", project)));
        assert_eq!(code, ErrorCode::AuthForbidden);
    }
    // What happens after every later pause of the machine is not its to say either; for its own pause it is.
    let mut p = asked();
    (p.after_restart, p.save_setting) = (After::GoOn as i32, true);
    let code = refusal(&g, Cmd::AgentsPause(signed(&key, p.clone())));
    assert_eq!(code, ErrorCode::AuthForbidden);
    p.save_setting = false;
    g.pause_action(&Cmd::AgentsPause(signed(&key, p)), NOW)
        .unwrap();
    let own = Cmd::AgentsResume(resume(&key, "p-1", "id:mine"));
    limited().pause_action(&own, NOW).unwrap();
}
