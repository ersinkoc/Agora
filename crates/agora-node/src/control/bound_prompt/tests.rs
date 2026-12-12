//! Synthetic PTY and local-control proofs for ADR-0153.

use super::tests::DeviceKey;
use super::*;
use crate::approvals::NodeApprovals;
use crate::grants::{Grants, SignedCommands};
use crate::supervisor::fake_agent_bin;
use agora_core::{NodeId, ProjectId};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use v1::agent_prompt_bound_receipt::State;

const NODE: &str = "fixture-node";
const TEXT: &str = "Reviewed café\n\tKeep this layout.";

const SYNTHETIC_ECHO_WAIT: Duration = Duration::from_secs(10);

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    rng: SystemRandom,
    key: EcdsaKeyPair,
    directory: Folder,
}

impl Fixture {
    fn new() -> Self {
        let rng = SystemRandom::new();
        let mut id = [0; 8];
        rng.fill(&mut id).unwrap();
        let path = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-preview-{}", crate::device_trust::hex(&id)));
        std::fs::create_dir(&path).unwrap();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        Self {
            rng,
            key,
            directory: Folder(path),
        }
    }

    #[cfg(unix)]
    fn ctx(&self, sup: Arc<Mutex<Supervisor>>) -> Arc<ControlContext> {
        self.ctx_with_policy(sup, SignedCommands(Vec::new()))
    }

    fn ctx_for_delivery(&self, sup: Arc<Mutex<Supervisor>>) -> Arc<ControlContext> {
        let mut ctx = self.control(sup, SignedCommands(Vec::new()));
        // The delivery test checks the signature, receipts and exact PTY bytes. Allow the synthetic
        // process and terminal reader more scheduling time to show the same verified echo.
        ctx.bound_terminal_timing.echo_wait = Some(SYNTHETIC_ECHO_WAIT);
        ctx.shared()
    }

    #[cfg(unix)]
    fn ctx_with_policy(
        &self,
        sup: Arc<Mutex<Supervisor>>,
        policy: SignedCommands,
    ) -> Arc<ControlContext> {
        self.control(sup, policy).shared()
    }

    fn control(&self, sup: Arc<Mutex<Supervisor>>, policy: SignedCommands) -> ControlContext {
        let approvals = Arc::new(NodeApprovals::new(
            NODE,
            Box::new(DeviceKey(self.key.public_key().as_ref().to_vec())),
        ));
        let grants = Arc::new(
            Grants::new(NODE, Arc::clone(&approvals), policy)
                .with_directory_nonce_file(self.directory.0.join("nonces")),
        );
        ControlContext::new(
            sup,
            Vec::new(),
            self.directory.0.clone(),
            NODE.into(),
            None,
            None,
            Some(approvals),
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_local_review_grants(grants)
    }

    fn terminal(&self, sup: &mut Supervisor, kind: &str, mode: &str) -> (AgentId, PathBuf) {
        let record = self.directory.0.join(kind);
        let exe = fake_agent_bin::path_buf();
        let manifest = format!(
            r#"
kind = {kind:?}
version = "1"
display_name = "Synthetic composer"
min_engine = 1
input_box = '^BEGIN\n>[^\S\n]?((?s:.*?))\nEND$'
[process]
launch = [{exe:?}, "--preview-input", {mode:?}, {record:?}]
[mcp]
method = "env"
[mcp.env]
FIXTURE_ENDPOINT = "{{mcp_command}} mesh stdio"
[[rules]]
id = "busy"
state = "working"
priority = 2
region = "bottom_non_empty_lines(12)"
contains = "BUSY-FIXTURE"
[[rules]]
id = "idle"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
any = [{{ contains = "READY-FIXTURE" }}, {{ contains = "TYPED-FIXTURE" }}]
[[ready]]
id = "ready"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
regex = '^READY-FIXTURE\nBEGIN\n>[^\S\n]*\nEND$'
[[typed]]
id = "typed"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
regex = '^TYPED-FIXTURE\nBEGIN\n>[^\S\n]+\S(?s:.*?)\nEND$'
all = [{{ contains = "TYPED-FIXTURE" }}]
"#,
            exe = exe.to_str().unwrap(),
            record = record.to_str().unwrap(),
        );
        sup.register(agora_adapters::Manifest::parse(&manifest).unwrap());
        let id = sup
            .start_in_directory(
                &StartRequest {
                    kind: kind.into(),
                    checkout: self.directory.0.clone(),
                    worktree_root: self.directory.0.clone(),
                    name: kind.into(),
                    base: None,
                },
                ProjectId::new(None, &"a".repeat(40)).unwrap(),
                Instant::now(),
            )
            .unwrap();
        let marker = if mode == "busy" {
            "BUSY-FIXTURE"
        } else {
            "READY-FIXTURE"
        };
        // A loaded machine can take several seconds to schedule the synthetic PTY process and paint its first screen. Eight seconds
        // was too tight (twice observed, and the `slow` fixture proves it): a longer bound keeps a valid first message instead of
        // losing it, while still refusing an agent that never draws a composer at all.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let terminal = sup.terminal(&id).unwrap();
            // ConPTY can paint the state marker before the rest of the composer.
            if terminal.snapshot().lines.windows(4).any(|lines| {
                lines[0].trim_end() == marker
                    && lines[1].trim_end() == "BEGIN"
                    && lines[2].trim_end() == ">"
                    && lines[3].trim_end() == "END"
            }) {
                assert_eq!(terminal.bracketed_paste(), mode != "unframed");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "synthetic agent never drew its composer (exit {:?}); its screen:\n{}",
                terminal.exit_status(),
                terminal.snapshot().lines.join("\n").trim_end()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        (id, record)
    }

    fn sign(&self, bytes: &[u8]) -> Vec<u8> {
        self.key.sign(&self.rng, bytes).unwrap().as_ref().to_vec()
    }

    fn authorization(&self, nonce: &[u8]) -> v1::DirectoryAuthorization {
        v1::DirectoryAuthorization {
            device_id: "fixture-device".into(),
            nonce: crate::device_trust::hex(nonce),
            expires_at_ms: crate::grants::now_ms() + 60_000,
            signature: Vec::new(),
        }
    }

    #[cfg(unix)]
    fn submit(&self, id: &AgentId, run: [u8; 16], number: u8) -> v1::AgentPromptBound {
        self.signed_input(id, run, number, TEXT)
    }

    #[cfg(unix)]
    fn signed_input(
        &self,
        id: &AgentId,
        run: [u8; 16],
        number: u8,
        text: &str,
    ) -> v1::AgentPromptBound {
        self.signed_input_until(id, run, number, text, crate::grants::now_ms() + 60_000)
    }

    fn signed_input_until(
        &self,
        id: &AgentId,
        run: [u8; 16],
        number: u8,
        text: &str,
        expires_at_ms: u64,
    ) -> v1::AgentPromptBound {
        let input_id = vec![number; 16];
        let mut request = v1::AgentPromptBound {
            authorization: Some(v1::DirectoryAuthorization {
                expires_at_ms,
                ..self.authorization(&input_id)
            }),
            agent_id: id.as_str().into(),
            expected_run_id: run.to_vec(),
            input_id,
            text: text.into(),
            source: None,
        };
        let hash = digest(&SHA256, request.text.as_bytes())
            .as_ref()
            .try_into()
            .unwrap();
        let canonical = submit_bytes(NODE, &request, &hash).unwrap();
        request.authorization.as_mut().unwrap().signature = self.sign(&canonical);
        request
    }

    fn status(&self, request: &v1::AgentPromptBound, number: u8) -> Cmd {
        let mut status = v1::AgentPromptBoundStatus {
            authorization: Some(self.authorization(&[number; 16])),
            agent_id: request.agent_id.clone(),
            expected_run_id: request.expected_run_id.clone(),
            input_id: request.input_id.clone(),
        };
        let canonical = status_bytes(NODE, &status).unwrap();
        status.authorization.as_mut().unwrap().signature = self.sign(&canonical);
        Cmd::AgentPromptBoundStatus(status)
    }

    fn wait(
        &self,
        client: &mut Client,
        request: &v1::AgentPromptBound,
        first_nonce: u8,
    ) -> v1::AgentPromptBoundReceipt {
        // A loaded machine can stall the delivery for seconds: the asks back off (32 nonces cover about 30 s), never a fixed second.
        let mut pause = Duration::from_millis(30);
        for nonce in first_nonce..first_nonce + 32 {
            let actual = answer(client, self.status(request, nonce)).unwrap();
            if actual.state != i32::from(State::Queued) {
                return actual;
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_secs(1));
        }
        panic!("synthetic input remained queued");
    }
}

fn answer(client: &mut Client, command: Cmd) -> Result<v1::AgentPromptBoundReceipt, String> {
    let answer = client
        .request(
            &v1::CommandRequest {
                request_id: "fixture-request".into(),
                // Deliberately reuse the key across submits and status checks. Neither command can use the outer cache.
                idempotency_key: "fixture-key".into(),
                command: Some(command),
                ..Default::default()
            },
            // A loaded machine (the whole lib at a load of 15) took longer than 5 s to answer once.
            Duration::from_secs(30),
        )
        .unwrap();
    match answer.result.unwrap() {
        Res::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::AgentPromptBound(receipt)),
        }) => Ok(receipt),
        Res::Err(error) => Err(error.code),
        other => panic!("unexpected response {other:?}"),
    }
}

fn supervisor() -> Supervisor {
    Supervisor::new(crate::supervisor::SupervisorConfig {
        node: NodeId::new(NODE),
        restart: Default::default(),
        terminal: Default::default(),
        limits: Default::default(),
    })
}

fn wait_for_record(path: &Path, len: usize) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while std::fs::metadata(path).unwrap().len() < len as u64 {
        assert!(
            Instant::now() < deadline,
            "synthetic agent never received the expected bytes"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_notice_slot(sup: &Mutex<Supervisor>, agent: &AgentId, free: bool, deadline: Instant) {
    loop {
        let mut sup = sup.lock().unwrap();
        let available = sup.notice_begin(agent);
        if available {
            sup.notice_end(agent);
        }
        drop(sup);
        if available == free {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "typing slot did not become free={free}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
#[test]
fn a_slow_synthetic_agent_keeps_its_composer_after_a_loaded_start() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    // `slow` draws the composer after the old 8 s deadline: a loaded machine must not lose a valid start's first message.
    let (agent, _) = fixture.terminal(&mut sup, "preview-slow", "slow");
    assert!(sup.live_run_id(&agent).is_some());
}

#[cfg(unix)]
#[test]
fn exact_terminal_payload_signatures_retries_and_restart_through_local_control() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (agent, record) = fixture.terminal(&mut sup, "preview-ready", "ready");
    let run = sup.live_run_id(&agent).unwrap();
    let sup = Arc::new(Mutex::new(sup));
    let socket = fixture.directory.0.join("control");
    let server = ControlServer::start(&socket, fixture.ctx_for_delivery(Arc::clone(&sup))).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    let request = fixture.submit(&agent, run, 1);
    let submit = Cmd::AgentPromptBound(request.clone());
    assert_eq!(
        answer(&mut client, submit.clone()).unwrap().state,
        i32::from(State::Queued)
    );

    let mut tampered = request.clone();
    tampered.text.push('!');
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(tampered)).unwrap_err(),
        ErrorCode::ApprovalSignatureInvalid.as_str()
    );
    let conflicting = fixture.signed_input(&agent, run, 1, "A different reviewed note.");
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(conflicting)).unwrap_err(),
        ErrorCode::AgentInputConflict.as_str(),
    );
    let delivered = fixture.wait(&mut client, &request, 0x80);
    assert_eq!(delivered.state(), State::Delivered, "{:?}", delivered.error);
    assert_eq!(
        answer(&mut client, submit.clone()).unwrap().state,
        i32::from(State::Delivered)
    );

    let nonce_file = fixture.directory.0.join("nonces");
    let persisted = std::fs::read(&nonce_file).unwrap();
    std::fs::write(&nonce_file, b"invalid data").unwrap();
    assert_eq!(
        answer(&mut client, submit.clone()).unwrap().state,
        i32::from(State::Delivered),
        "an authenticated exact retry reads its receipt before the nonce store"
    );
    assert_eq!(
        answer(
            &mut client,
            Cmd::AgentPromptBound(fixture.submit(&agent, run, 2))
        )
        .unwrap_err(),
        ErrorCode::Internal.as_str(),
        "an unavailable nonce file refuses a fresh input"
    );
    std::fs::write(nonce_file, persisted).unwrap();

    drop(client);
    drop(server);
    // t-2103: the restarted server takes a socket path of its own. A child that another test thread has forked but not yet exec'd
    // holds a copy of the old listener's lock descriptor (flock), so the same path can be refused for a moment (AddrInUse). A node
    // restart in production is a new process and never meets this. The name stays short: on macOS the fixture's folder is already
    // long (`/private/var/folders/…/T/agora-preview-…`) and a socket path must fit in 103 bytes (t-2200).
    let socket = fixture.directory.0.join("c2");
    let _server = ControlServer::start(&socket, fixture.ctx(sup)).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(
        answer(&mut client, submit).unwrap().state,
        i32::from(State::Unconfirmed)
    );
    assert_eq!(
        answer(&mut client, fixture.status(&request, 0xc0))
            .unwrap()
            .state,
        i32::from(State::Unconfirmed)
    );
    let never_submitted = fixture.submit(&agent, run, 0xc0);
    assert_eq!(
        answer(&mut client, fixture.status(&never_submitted, 0xc1)).unwrap_err(),
        ErrorCode::AgentInputUnknown.as_str(),
    );

    let mut expected = b"\x1b[200~".to_vec();
    expected.extend_from_slice(TEXT.as_bytes());
    expected.extend_from_slice(b"\x1b[201~\r");
    wait_for_record(&record, expected.len());
    assert_eq!(std::fs::read(record).unwrap(), expected);
}

#[test]
fn expired_input_releases_the_typing_hold_before_the_line_unblocks() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (agent, record) = fixture.terminal(&mut sup, "preview-deadline", "ready");
    let run = sup.live_run_id(&agent).unwrap();
    let input = sup.terminal(&agent).unwrap().input_handle().unwrap();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    input
        .then(1, move |_| {
            let _ = blocked.recv();
        })
        .unwrap();

    assert!(sup.notice_begin(&agent));
    sup.notice_end(&agent);
    let sup = Arc::new(Mutex::new(sup));
    let socket = fixture.directory.0.join("control");
    let ctx = fixture.ctx_for_delivery(Arc::clone(&sup));
    let _server = ControlServer::start(&socket, Arc::clone(&ctx)).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    // Keep the signed input valid while the fixture waits to observe the typing hold.
    let expires_at = crate::grants::now_ms() + 60_000;
    let expired = fixture.signed_input_until(
        &agent,
        run,
        1,
        "Expired note must never reach the terminal.",
        expires_at,
    );
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(expired.clone()))
            .unwrap()
            .state(),
        State::Queued
    );
    wait_for_notice_slot(&sup, &agent, false, deadline);
    ctx.bound_terminal_timing.advance_to(expires_at);
    let cancelled = fixture.wait(&mut client, &expired, 0x80);
    wait_for_notice_slot(&sup, &agent, true, deadline);
    assert_eq!(cancelled.state(), State::Cancelled);
    assert_eq!(
        cancelled.error.unwrap().code,
        ErrorCode::ApprovalExpired.as_str()
    );
    assert!(std::fs::read(&record).unwrap().is_empty());

    // Let the line drain only after observing cancellation. A fresh note should write once, with no expired bytes in front.
    drop(release);
    let fresh = fixture.signed_input_until(&agent, run, 2, TEXT, expires_at + 60_000);
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(fresh.clone()))
            .unwrap()
            .state(),
        State::Queued
    );
    assert_eq!(
        fixture.wait(&mut client, &fresh, 0xa0).state(),
        State::Delivered
    );
    let expected = format!("\x1b[200~{TEXT}\x1b[201~\r");
    wait_for_record(&record, expected.len());
    assert_eq!(std::fs::read(record).unwrap(), expected.as_bytes());
}

#[test]
fn expired_input_releases_a_claimed_job_while_the_writer_is_blocked() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (agent, record) = fixture.terminal(&mut sup, "preview-writer", "ready");
    let run = sup.live_run_id(&agent).unwrap();
    let input = sup.terminal(&agent).unwrap().input_handle().unwrap();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let (locked, lock_observed) = std::sync::mpsc::sync_channel(0);
    let direct = input.clone();
    let writer = std::thread::spawn(move || {
        direct.hold_writer_for_test(|| {
            locked.send(()).unwrap();
            let _ = blocked.recv();
        });
    });
    lock_observed.recv_timeout(Duration::from_secs(30)).unwrap();

    let sup = Arc::new(Mutex::new(sup));
    let socket = fixture.directory.0.join("control");
    let ctx = fixture.ctx_for_delivery(Arc::clone(&sup));
    let _server = ControlServer::start(&socket, Arc::clone(&ctx)).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let expires_at = crate::grants::now_ms() + 60_000;
    let expired = fixture.signed_input_until(
        &agent,
        run,
        1,
        "Expired note must never reach the terminal.",
        expires_at,
    );
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(expired.clone()))
            .unwrap()
            .state(),
        State::Queued
    );
    while !input.has_claimed_job_for_test() {
        assert!(
            Instant::now() < deadline,
            "the input line did not claim the job"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    ctx.bound_terminal_timing.advance_to(expires_at);
    let cancelled = fixture.wait(&mut client, &expired, 0x80);
    wait_for_notice_slot(&sup, &agent, true, deadline);
    assert_eq!(cancelled.state(), State::Cancelled);
    assert_eq!(
        cancelled.error.unwrap().code,
        ErrorCode::ApprovalExpired.as_str()
    );
    assert!(std::fs::read(&record).unwrap().is_empty());

    drop(release);
    writer.join().unwrap();
    let fresh = fixture.signed_input_until(&agent, run, 2, TEXT, expires_at + 60_000);
    answer(&mut client, Cmd::AgentPromptBound(fresh.clone())).unwrap();
    assert_eq!(
        fixture.wait(&mut client, &fresh, 0xa0).state(),
        State::Delivered
    );
    let expected = format!("\x1b[200~{TEXT}\x1b[201~\r");
    wait_for_record(&record, expected.len());
    assert_eq!(std::fs::read(record).unwrap(), expected.as_bytes());
}

#[cfg(unix)]
#[test]
fn revocation_refuses_queued_terminal_feedback_before_any_byte() {
    for revoke_trust in [false, true] {
        let fixture = Fixture::new();
        let mut sup = supervisor();
        let (agent, record) = fixture.terminal(&mut sup, "preview-revoked", "ready");
        let run = sup.live_run_id(&agent).unwrap();
        let input = sup.terminal(&agent).unwrap().input_handle().unwrap();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        input
            .then(1, move |_| {
                let _ = blocked.recv();
            })
            .unwrap();

        let sup = Arc::new(Mutex::new(sup));
        let commands = vec!["agent.prompt_bound".into()];
        let ctx = fixture.ctx_with_policy(Arc::clone(&sup), SignedCommands(commands.clone()));
        let grants = ctx.local_review_grants.as_ref().unwrap();
        let approvals = ctx.approvals.as_ref().unwrap();
        let now = crate::grants::now_ms();
        let expires_at_ms = now + 60_000;
        let scope = format!("agent:{}", agent.as_str());
        let grant_id = "fixture-grant";
        let signed =
            crate::grants::signed_message(NODE, grant_id, &scope, &commands, expires_at_ms);
        grants
            .create(
                &v1::GrantCreate {
                    grant_id: grant_id.into(),
                    scope,
                    commands,
                    signer_device_id: "fixture-device".into(),
                    expires_at_ms,
                    signature: fixture.sign(&signed),
                },
                now,
            )
            .unwrap();

        let socket = fixture.directory.0.join("control");
        let _server = ControlServer::start(&socket, Arc::clone(&ctx)).unwrap();
        let mut client = Client::connect(&socket).unwrap();
        let request = fixture.submit(&agent, run, 1);
        assert_eq!(
            answer(&mut client, Cmd::AgentPromptBound(request.clone()))
                .unwrap()
                .state(),
            State::Queued
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        wait_for_notice_slot(&sup, &agent, false, deadline);
        let expected = if revoke_trust {
            approvals.set_verifier(Box::new(DeviceKey(Vec::new())));
            ErrorCode::ApprovalSignatureInvalid
        } else {
            grants.revoke(grant_id);
            ErrorCode::ApprovalGrantRequired
        };
        drop(release);
        wait_for_notice_slot(&sup, &agent, true, deadline);
        // A newly trusted device can inspect the completed refusal. While untrusted it cannot read the receipt.
        if revoke_trust {
            approvals.set_verifier(Box::new(DeviceKey(
                fixture.key.public_key().as_ref().to_vec(),
            )));
        }
        let refused = fixture.wait(&mut client, &request, 0x80);
        assert_eq!(refused.state(), State::Cancelled);
        assert_eq!(refused.error.unwrap().code, expected.as_str());
        assert!(std::fs::read(record).unwrap().is_empty());
    }
}

#[cfg(unix)]
#[test]
fn unsafe_composers_refuse_input_and_a_modal_after_the_paste_prevents_enter() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (busy, busy_record) = fixture.terminal(&mut sup, "preview-busy", "busy");
    let (unframed, unframed_record) = fixture.terminal(&mut sup, "preview-unframed", "unframed");
    let (shell, shell_record) = fixture.terminal(&mut sup, "shell", "ready");
    let (ready, ready_record) = fixture.terminal(&mut sup, "preview-markers", "ready");
    let (held, held_record) = fixture.terminal(&mut sup, "preview-modal", "dialog");
    let unframed_request = fixture.submit(&unframed, sup.live_run_id(&unframed).unwrap(), 1);
    let shell_request = fixture.submit(&shell, sup.live_run_id(&shell).unwrap(), 2);
    let old_run = sup.live_run_id(&busy).unwrap();
    let queued = fixture.submit(&busy, old_run, 3);
    let forged_composer =
        fixture.signed_input(&ready, sup.live_run_id(&ready).unwrap(), 4, "TYPED-FIXTURE");
    let modal = fixture.submit(&held, sup.live_run_id(&held).unwrap(), 6);
    let sup = Arc::new(Mutex::new(sup));
    let socket = fixture.directory.0.join("control");
    let _server = ControlServer::start(&socket, fixture.ctx(Arc::clone(&sup))).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    for request in [unframed_request, shell_request, forged_composer] {
        assert_eq!(
            answer(&mut client, Cmd::AgentPromptBound(request)).unwrap_err(),
            ErrorCode::AgentPromptUnsupported.as_str()
        );
    }
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(queued.clone()))
            .unwrap()
            .state,
        i32::from(State::Queued)
    );
    {
        let mut sup = sup.lock().unwrap();
        sup.stop(&busy).unwrap();
        sup.resume(&busy, Instant::now()).unwrap();
        assert_ne!(sup.live_run_id(&busy).unwrap(), old_run);
    }
    let cancelled = fixture.wait(&mut client, &queued, 0x80);
    assert_eq!(cancelled.state, i32::from(State::Cancelled));
    assert_eq!(
        cancelled.error.unwrap().code,
        ErrorCode::AgentRunChanged.as_str()
    );
    assert_eq!(
        answer(
            &mut client,
            Cmd::AgentPromptBound(fixture.submit(&busy, old_run, 5))
        )
        .unwrap_err(),
        ErrorCode::AgentRunChanged.as_str()
    );
    for record in [busy_record, unframed_record, shell_record, ready_record] {
        assert!(std::fs::read(record).unwrap().is_empty());
    }
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(modal.clone()))
            .unwrap()
            .state,
        i32::from(State::Queued)
    );
    let partial = fixture.wait(&mut client, &modal, 0xa0);
    assert_eq!(partial.state, i32::from(State::Unconfirmed));
    let expected = format!("\x1b[200~{TEXT}\x1b[201~");
    assert_eq!(std::fs::read(held_record).unwrap(), expected.as_bytes());
}

#[cfg(unix)]
#[test]
fn a_direct_key_during_echo_gets_through_and_prevents_the_reviewed_enter() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (agent, record) = fixture.terminal(&mut sup, "preview-interrupted", "interrupted");
    let request = fixture.submit(&agent, sup.live_run_id(&agent).unwrap(), 1);
    let socket = fixture.directory.0.join("control");
    let _server = ControlServer::start(&socket, fixture.ctx(Arc::new(Mutex::new(sup)))).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(request.clone()))
            .unwrap()
            .state,
        i32::from(State::Queued)
    );
    let framed = format!("\x1b[200~{TEXT}\x1b[201~");
    wait_for_record(&record, framed.len());
    client
        .call(Cmd::TerminalInput(v1::TerminalInput {
            terminal_id: terminal_id_of(&agent),
            data: vec![b'x'],
        }))
        .unwrap()
        .unwrap();
    assert_eq!(
        fixture.wait(&mut client, &request, 0x80).state,
        i32::from(State::Unconfirmed)
    );
    assert_eq!(
        std::fs::read(record).unwrap(),
        format!("{framed}x").as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn a_replaced_terminal_releases_the_old_pastes_notice_hold() {
    let fixture = Fixture::new();
    let mut sup = supervisor();
    let (agent, record) = fixture.terminal(&mut sup, "preview-restarted", "interrupted");
    let original = sup.live_run_id(&agent).unwrap();
    let request = fixture.submit(&agent, original, 1);
    let sup = Arc::new(Mutex::new(sup));
    let socket = fixture.directory.0.join("control");
    let _server = ControlServer::start(&socket, fixture.ctx(Arc::clone(&sup))).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(
        answer(&mut client, Cmd::AgentPromptBound(request.clone()))
            .unwrap()
            .state,
        i32::from(State::Queued)
    );
    let framed = format!("\x1b[200~{TEXT}\x1b[201~");
    wait_for_record(&record, framed.len());
    {
        let mut sup = sup.lock().unwrap();
        assert!(!sup.notice_begin(&agent));
        sup.stop(&agent).unwrap();
        sup.resume(&agent, Instant::now()).unwrap();
        assert_ne!(sup.live_run_id(&agent).unwrap(), original);
    }
    assert_eq!(
        fixture.wait(&mut client, &request, 0x80).state,
        i32::from(State::Unconfirmed)
    );
    assert!(sup.lock().unwrap().notice_begin(&agent));
    assert_eq!(std::fs::read(record).unwrap(), framed.as_bytes());
}
