//! ADR-0169 Amendment B (t-6526): a machine's flow took a `message` step to the person on its own board and says which
//! (`FlowPersonMessage`). The hub writes that person's row only from what the owner signed: the flow it holds in force for that machine
//! and project must have the event's hash, its statement must hash to it and still verify with the signing device this hub knows, and
//! the step must be a `message` step to the person in that statement. The text is the step's own, and the person is the owner of the
//! signing device on this hub, never one the machine names. Anything else is dropped and logged.
//!
//! A machine that says a valid step again and again, each time with a new time (so a new row), is bounded (review of t-6526 step 2): at
//! most [`MAX_PER_STEP`] are kept per writer, project and step in [`RATE_WINDOW`], and a time more than [`AHEAD_MS`] past the hub's
//! clock is dropped.

use agora_core::flow::{Kind, MessageTo};
use agora_protocol::v1;

use super::*;

/// The longest task id kept from a machine's event (a task id is short: `t-123`, a UUID).
const TASK_ID_MAX: usize = 64;
/// The most flow messages kept from one machine's events for one project and step in [`RATE_WINDOW`].
pub(crate) const MAX_PER_STEP: usize = 60;
pub(crate) const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(3_600);
/// How far past the hub's clock a machine's time of a step may be (a machine's clock a little ahead).
pub(crate) const AHEAD_MS: u64 = 5 * 60 * 1000;

/// A task id as a machine names it: 1 to [`TASK_ID_MAX`] of `A-Z a-z 0-9 . _ : -`.
fn plain_task_id(id: &str) -> bool {
    (1..=TASK_ID_MAX).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// Why a machine's flow message was not kept (said in the log only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dropped {
    NoFlowInForce,
    OtherVersion,
    BytesNotTheHash,
    SignerUnknown,
    Signature,
    OtherProject,
    Unreadable,
    NotAMessageToThePerson,
    TaskId,
    /// Its time is more than [`AHEAD_MS`] past the hub's clock.
    Ahead,
    /// [`MAX_PER_STEP`] were kept for that writer, project and step in [`RATE_WINDOW`].
    TooMany,
    NotStored,
}

/// The row a machine's event `m` makes, as `flow_message_row` keeps it, and its person: only when the flow `view` holds in force for
/// `producer` says so (see the module).
pub(crate) fn person_row(
    view: &crate::projection::View,
    devices: &crate::devices::Devices<'_>,
    producer: &str,
    m: &v1::FlowPersonMessage,
    now_ms: u64,
) -> Result<(String, (String, Vec<u8>)), Dropped> {
    let project = agora_core::fold_project_id(&m.project_id).into_owned();
    let key = (producer.to_owned(), project.clone());
    // ADR-0169 Amendment D (t-11088 b3c): the board's flow the message names, the last enabled or one beside it.
    let change = view
        .flows
        .get(&key)
        .into_iter()
        .chain(
            view.flows_beside
                .get(&key)
                .into_iter()
                .flatten()
                .map(|(c, _)| c),
        )
        .find(|c| c.flow_sha256 == m.flow_sha256)
        .or_else(|| view.flows.get(&key))
        .ok_or(Dropped::NoFlowInForce)?;
    let statement = change
        .statement
        .as_ref()
        .filter(|s| change.flow_sha256 == m.flow_sha256 && s.flow_sha256 == m.flow_sha256)
        .ok_or(Dropped::OtherVersion)?;
    if ring::digest::digest(&ring::digest::SHA256, &statement.flow).as_ref()
        != m.flow_sha256.as_slice()
    {
        return Err(Dropped::BytesNotTheHash);
    }
    let (person, key) = devices
        .live_owner_of(&statement.signer_device_id)
        .ok()
        .flatten()
        .ok_or(Dropped::SignerUnknown)?;
    // ADR-0169 Amendment D (t-11088 b3b): signed under the v1 domain or the v2 one, as a flow is taken.
    if agora_protocol::flow::enables(statement, |message: &[u8]| {
        crate::devices::verifies(&key, message, &statement.signature)
    })
    .is_none()
    {
        return Err(Dropped::Signature);
    }
    if agora_core::fold_project_id(&statement.project_id) != project {
        return Err(Dropped::OtherProject);
    }
    let flow = agora_core::flow::parse(&statement.flow).map_err(|_| Dropped::Unreadable)?;
    let text = flow
        .steps
        .iter()
        .find(|s| s.id == m.step_id)
        .and_then(|s| match &s.kind {
            Kind::Message {
                to: MessageTo::Person,
                text,
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .ok_or(Dropped::NotAMessageToThePerson)?;
    if !plain_task_id(&m.task_id) {
        return Err(Dropped::TaskId);
    }
    if m.at_ms > now_ms.saturating_add(AHEAD_MS) {
        return Err(Dropped::Ahead);
    }
    let row = crate::project_notice::flow_message_row(
        &person,
        &crate::project_notice::FlowMessage {
            writer: producer,
            project: &project,
            flow_sha256: &m.flow_sha256,
            flow_name: &statement.name,
            task: &m.task_id,
            step: &m.step_id,
            text,
            at_ms: m.at_ms,
        },
        now_ms,
    );
    Ok((person, row))
}

impl Hub {
    /// A machine's `FlowPersonMessage`, ingested now: kept for the person who signed the flow in force, or dropped and logged.
    pub(super) fn node_flow_person_message(
        &self,
        view: &crate::projection::View,
        producer: &str,
        m: &v1::FlowPersonMessage,
        now_ms: u64,
    ) -> Result<(), Dropped> {
        let devices = crate::devices::Devices::new(self.store());
        // Counted only for a step the statement says, so a machine's invalid events never use up a valid step's room; one refusal in a
        // span is logged, the rest are dropped quietly.
        let mut quiet = false;
        let kept =
            person_row(view, &devices, producer, m, now_ms).and_then(|(person, (key, bytes))| {
                let rate_key = format!(
                    "{producer}\0{}\0{}",
                    agora_core::fold_project_id(&m.project_id),
                    m.step_id
                );
                match self
                    .flow_person_rates
                    .admit(&rate_key, std::time::Instant::now())
                {
                    crate::dispatch::Admit::Yes => {}
                    crate::dispatch::Admit::First => return Err(Dropped::TooMany),
                    crate::dispatch::Admit::Again => {
                        quiet = true;
                        return Err(Dropped::TooMany);
                    }
                }
                self.store()
                    .set_setting(&key, &bytes)
                    .map_err(|_| Dropped::NotStored)?;
                Ok(person)
            });
        match kept {
            Ok(person) => {
                if let Err(e) = crate::project_notice::flow_messages_prune(
                    self.store(),
                    &person,
                    self.notices_aged_ms(now_ms),
                ) {
                    crate::log_line!("flow messages not pruned: {e:?}");
                }
                self.raise_personal_hint(&person);
                Ok(())
            }
            Err(why) if quiet => Err(why),
            Err(why) => {
                crate::log_line!(
                    "flow: {producer}: a message to the person on {} dropped ({why:?})",
                    m.project_id.chars().take(64).collect::<String>()
                );
                Err(why)
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{
        Event, FlowChanged, FlowPersonMessage, FlowState, FlowStatement, PersonalNoticesPage,
    };
    use prost::Message;

    const TEXT: &str = "Task waits for your look.";

    fn flow_toml() -> Vec<u8> {
        format!(
            "format = 1\nname = \"lead-dev\"\nslots = [\"dev\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"tell\"\n\n\
             [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"person\"\ntext = \"{TEXT}\"\nnext = \"lead\"\n\n\
             [[steps]]\nid = \"lead\"\nkind = \"message\"\nto = \"leader\"\ntext = \"done\"\nnext = \"take\"\n"
        )
        .into_bytes()
    }

    fn sha(bytes: &[u8]) -> Vec<u8> {
        ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref()
            .to_vec()
    }

    /// The owner's statement for `p`, signed by their device `d1` with `key`.
    fn statement(key: &crate::devices::tests::Key) -> FlowStatement {
        let flow = flow_toml();
        assert!(
            agora_core::flow::parse(&flow).is_ok(),
            "the test's flow reads"
        );
        let mut s = FlowStatement {
            project_id: "p".into(),
            name: "lead-dev".into(),
            flow_sha256: sha(&flow),
            flow,
            team_version: 2,
            issued_at_ms: 1_000,
            expires_at_ms: 2_000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        s.signature = key.sign(&agora_protocol::flow::message_of(&s));
        s
    }

    fn event(node: &str, seq: u64, body: Body) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(body),
        }
        .encode_to_vec()
    }

    fn enabled(s: &FlowStatement) -> Body {
        Body::FlowChanged(FlowChanged {
            project_id: "p".into(),
            name: s.name.clone(),
            flow_sha256: s.flow_sha256.clone(),
            state: FlowState::Enabled as i32,
            team_version: 2,
            statement: Some(s.clone()),
            ..Default::default()
        })
    }

    fn told(sha: &[u8], task: &str, step: &str, at_ms: u64) -> Body {
        Body::FlowPersonMessage(FlowPersonMessage {
            project_id: "p".into(),
            flow_sha256: sha.to_vec(),
            task_id: task.into(),
            step_id: step.into(),
            at_ms,
        })
    }

    fn page(hub: &Hub, user: &str) -> v1::PersonalNoticesPageResult {
        let req = PersonalNoticesPage {
            limit: 50,
            ..Default::default()
        };
        hub.personal_notices_page(user, None, &req, crate::server::now_ms())
            .unwrap()
    }

    fn open<'a>(
        hub: &'a Hub,
        sup: &'a agora_protocol::handshake::Support,
        node: &str,
    ) -> crate::session::NodeSession<&'a SqliteStore> {
        let mut s = crate::session::NodeSession::new(hub.store(), node, sup);
        s.hello(
            &v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                build: "t".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        s.resume(&v1::Resume::default()).unwrap();
        s
    }

    fn texts(p: &v1::PersonalNoticesPageResult) -> Vec<(String, String, String, String)> {
        p.flow_messages
            .iter()
            .map(|m| {
                (
                    m.project_id.clone(),
                    m.task_id.clone(),
                    m.flow_name.clone(),
                    m.text.clone(),
                )
            })
            .collect()
    }

    /// ADR-0169 Amendment B decisions 1 and 3 (t-6526): a machine's message step is kept for the owner of the device that signed the
    /// flow in force, with the step's text from the statement, once however often it is said; a step the statement does not have or
    /// that is not a message to the person, another version, another machine, a statement whose signature does not hold, or one whose
    /// device this hub does not know, is dropped.
    #[test]
    fn a_machines_flow_message_is_kept_only_as_the_owners_signed_statement_says() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = agora_protocol::handshake::Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let key = crate::devices::tests::Key::new();
        let real = crate::server::now_ms();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let s = statement(&key);
        let (mut n1, mut n2) = (open(&hub, &sup, "n1"), open(&hub, &sup, "n2"));
        // Nothing in force yet: dropped.
        assert_eq!(
            hub.node_flow_person_message(
                &hub.view().0,
                "n1",
                &FlowPersonMessage {
                    project_id: "p".into(),
                    flow_sha256: s.flow_sha256.clone(),
                    task_id: "t-1".into(),
                    step_id: "tell".into(),
                    at_ms: 5,
                },
                real
            ),
            Err(Dropped::NoFlowInForce)
        );
        hub.ingest(&mut n1, &event("n1", 1, enabled(&s))).unwrap();
        let hint = hub.personal_hint("owner");
        hub.ingest(
            &mut n1,
            &event("n1", 2, told(&s.flow_sha256, "t-1", "tell", 5)),
        )
        .unwrap();
        let want = vec![(
            "p".to_string(),
            "t-1".to_string(),
            "lead-dev".to_string(),
            TEXT.to_string(),
        )];
        assert_eq!(texts(&page(&hub, "owner")), want);
        assert!(page(&hub, "owner").notices.is_empty());
        assert_eq!(
            hub.personal_hint("owner"),
            hint + 1,
            "the owner's windows read again"
        );
        // Said again (a resend, or the same step at the same time under a new number): one row.
        hub.ingest(
            &mut n1,
            &event("n1", 2, told(&s.flow_sha256, "t-1", "tell", 5)),
        )
        .unwrap();
        hub.ingest(
            &mut n1,
            &event("n1", 3, told(&s.flow_sha256, "t-1", "tell", 5)),
        )
        .unwrap();
        assert_eq!(texts(&page(&hub, "owner")), want);
        // What the statement does not say, another version, another machine: dropped, nothing kept.
        let view = hub.view().0;
        let dropped = |node: &str, sha: &[u8], task: &str, step: &str| {
            let Body::FlowPersonMessage(m) = told(sha, task, step, 9) else {
                unreachable!()
            };
            hub.node_flow_person_message(&view, node, &m, real)
                .unwrap_err()
        };
        assert_eq!(
            dropped("n1", &s.flow_sha256, "t-1", "nope"),
            Dropped::NotAMessageToThePerson
        );
        assert_eq!(
            dropped("n1", &s.flow_sha256, "t-1", "lead"),
            Dropped::NotAMessageToThePerson
        );
        assert_eq!(
            dropped("n1", &s.flow_sha256, "t-1", "take"),
            Dropped::NotAMessageToThePerson
        );
        assert_eq!(
            dropped("n1", &[9; 32], "t-1", "tell"),
            Dropped::OtherVersion
        );
        assert_eq!(
            dropped("n2", &s.flow_sha256, "t-1", "tell"),
            Dropped::NoFlowInForce
        );
        assert_eq!(
            dropped("n1", &s.flow_sha256, "t 1\n", "tell"),
            Dropped::TaskId
        );
        assert_eq!(dropped("n1", &s.flow_sha256, "", "tell"), Dropped::TaskId);
        // A machine's own statement whose signature does not hold (its text changed after signing): dropped.
        let mut forged = s.clone();
        forged.flow = flow_toml()
            .iter()
            .map(|b| if *b == b'w' { b'W' } else { *b })
            .collect();
        forged.flow_sha256 = sha(&forged.flow);
        hub.ingest(&mut n2, &event("n2", 1, enabled(&forged)))
            .unwrap();
        let view = hub.view().0;
        let Body::FlowPersonMessage(m) = told(&forged.flow_sha256, "t-2", "tell", 9) else {
            unreachable!()
        };
        assert_eq!(
            hub.node_flow_person_message(&view, "n2", &m, real),
            Err(Dropped::Signature)
        );
        // Hash and bytes that differ: dropped before the signature is read.
        let mut torn = s.clone();
        torn.flow.push(b'\n');
        hub.ingest(&mut n2, &event("n2", 2, enabled(&torn)))
            .unwrap();
        let view = hub.view().0;
        let Body::FlowPersonMessage(m) = told(&s.flow_sha256, "t-2", "tell", 9) else {
            unreachable!()
        };
        assert_eq!(
            hub.node_flow_person_message(&view, "n2", &m, real),
            Err(Dropped::BytesNotTheHash)
        );
        // The signing device revoked on this hub: dropped.
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE user_devices SET revoked_ms = 1 WHERE device_id = 'd1'",
                [],
            )
            .unwrap();
        let view = hub.view().0;
        let Body::FlowPersonMessage(m) = told(&s.flow_sha256, "t-3", "tell", 9) else {
            unreachable!()
        };
        assert_eq!(
            hub.node_flow_person_message(&view, "n1", &m, real),
            Err(Dropped::SignerUnknown)
        );
        assert_eq!(texts(&page(&hub, "owner")), want, "still the one row");
        assert!(
            texts(&page(&hub, "n1")).is_empty(),
            "never a person the machine names"
        );
    }

    /// Review of t-6526 step 2: a machine that says a valid step again and again, each time with a new time, gets at most
    /// [`MAX_PER_STEP`] rows kept for that project and step in an hour, and a time more than [`AHEAD_MS`] past the hub's clock is
    /// dropped; an invalid step uses none of the room.
    #[test]
    fn a_machine_saying_a_step_again_and_again_is_bounded() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = agora_protocol::handshake::Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let key = crate::devices::tests::Key::new();
        let real = crate::server::now_ms();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let s = statement(&key);
        let mut n1 = open(&hub, &sup, "n1");
        hub.ingest(&mut n1, &event("n1", 1, enabled(&s))).unwrap();
        let view = hub.view().0;
        let say = |step: &str, at_ms: u64| {
            let Body::FlowPersonMessage(m) = told(&s.flow_sha256, "t-1", step, at_ms) else {
                unreachable!()
            };
            hub.node_flow_person_message(&view, "n1", &m, real)
        };
        // Ahead of the hub's clock: dropped; just within: kept.
        assert_eq!(say("tell", real + AHEAD_MS + 1), Err(Dropped::Ahead));
        assert_eq!(say("tell", real + AHEAD_MS), Ok(()));
        // An invalid step uses none of the room.
        for _ in 0..MAX_PER_STEP {
            assert_eq!(say("lead", real), Err(Dropped::NotAMessageToThePerson));
        }
        for i in 1..MAX_PER_STEP as u64 {
            assert_eq!(say("tell", real - i), Ok(()), "row {i}");
        }
        assert_eq!(say("tell", real - 1_000), Err(Dropped::TooMany));
        assert_eq!(say("tell", real - 1_001), Err(Dropped::TooMany));
        // The rows kept: the newest 50 of the 60 (the person's own limit).
        assert_eq!(
            page(&hub, "owner").flow_messages.len(),
            crate::project_notice::FLOW_PER_RECIPIENT
        );
    }

    /// F518959: a hub whose clock reads 40 days ahead for one message keeps the person's older ones; once the clock has run evenly for a
    /// while, what is older than 30 days goes.
    #[test]
    fn one_look_at_a_clock_that_reads_ahead_removes_no_message() {
        const DAY: u64 = 24 * 3_600_000;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = agora_protocol::handshake::Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let key = crate::devices::tests::Key::new();
        let real = crate::server::now_ms();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let s = statement(&key);
        let mut n1 = open(&hub, &sup, "n1");
        hub.ingest(&mut n1, &event("n1", 1, enabled(&s))).unwrap();
        let view = hub.view().0;
        let say = |now: u64| {
            let Body::FlowPersonMessage(m) = told(&s.flow_sha256, "t-1", "tell", now) else {
                unreachable!()
            };
            hub.node_flow_person_message(&view, "n1", &m, now)
        };
        assert_eq!(say(real - 1_000), Ok(()));
        assert_eq!(say(real + 40 * DAY), Ok(()));
        assert_eq!(say(real), Ok(()));
        let kept = page(&hub, "owner").flow_messages;
        assert_eq!(kept.len(), 3, "{kept:?}");
        // The clock alone: trusted once it ran evenly for a quarter of an hour, not after a jump.
        let start = std::time::Instant::now() + std::time::Duration::from_secs(3_600);
        let minutes = |m: u64| std::time::Duration::from_secs(m * 60);
        let _ = hub.notices_aged_ms_at(real, start);
        let later = real + 20 * 60_000;
        assert_eq!(
            hub.notices_aged_ms_at(later, start + minutes(20)),
            Some(later)
        );
        let ahead = later + 40 * DAY;
        assert_eq!(hub.notices_aged_ms_at(ahead, start + minutes(21)), None);
    }

    /// ADR-0169 Amendment B decision 4 (t-6526): the hub's own runner of a shared project keeps a `message` step to the person for the
    /// person who enabled the flow, with the step's text, in the step's commit, and tells their windows; the leader's message is not one.
    #[test]
    fn the_hubs_runner_keeps_a_message_step_for_the_person_who_enabled_the_flow() {
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = agora_protocol::handshake::Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let (_link, _rx) = hub.router().register_with_capabilities("n2", Vec::new());
        // The project on two machines: a shared board.
        let (mut n1, mut n2) = (open(&hub, &sup, "n1"), open(&hub, &sup, "n2"));
        for (node, session) in [("n1", &mut n1), ("n2", &mut n2)] {
            let online = Body::NodeOnline(v::NodeOnline {
                node_id: node.into(),
                hostname: "h".into(),
                os: "linux".into(),
                build: "b".into(),
                ..Default::default()
            });
            hub.ingest(session, &event(node, 1, online)).unwrap();
            let checkout = Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: format!("c-{node}"),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            });
            hub.ingest(session, &event(node, 2, checkout)).unwrap();
        }
        let lead = Body::AgentStarted(v::AgentStarted {
            agent_id: "lead".into(),
            project_id: "p".into(),
            node_id: "n2".into(),
            worktree_id: "w".into(),
            kind: "shell".into(),
            level: 2,
            first_run_id: vec![1; 16],
            run_id: vec![2; 16],
            ..Default::default()
        });
        hub.ingest(&mut n2, &event("n2", 3, lead)).unwrap();
        let call = |tool: &str, args: &str| v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &call("task_list", "{}"), now);
        assert!(hub.boards.has("p"), "the shared board");
        let key = crate::devices::tests::Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let leader = v::CommandRequest {
            command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                project_id: "p".into(),
                expected_team_version: 0,
                agent: Some(v::TeamAgentIdentity {
                    node_id: "n2".into(),
                    agent_id: "lead".into(),
                    first_run_id: vec![1; 16],
                }),
                expected_run_id: vec![2; 16],
                change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
            })),
            ..Default::default()
        };
        hub.shared_team_command(&leader, "owner", now)
            .unwrap()
            .unwrap();
        let _ = hub.board_call("n2", &call("task_create", r#"{"title":"First"}"#), now);
        super::super::tests::hub_tests::all_to_do(&hub, now);
        let flow = format!(
            "format = 1\nname = \"triage\"\nslots = []\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"tell\"\n\n\
             [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"person\"\ntext = \"{TEXT}\"\nnext = \"lead\"\n\n\
             [[steps]]\nid = \"lead\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Look at it.\"\nnext = \"hold\"\n\n\
             [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nseconds = 5\nnext = \"take\"\n\
             timeout = {{ to = \"take\", note = \"Nobody took it.\" }}\n"
        )
        .into_bytes();
        assert!(
            agora_core::flow::parse(&flow).is_ok(),
            "the test's flow reads"
        );
        let mut s = FlowStatement {
            project_id: "p".into(),
            name: "triage".into(),
            flow_sha256: sha(&flow),
            flow,
            team_version: 2,
            issued_at_ms: real,
            expires_at_ms: real + 30 * 60 * 1000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        s.signature = key.sign(&agora_protocol::flow::message_of(&s));
        let enable = v::CommandRequest {
            command: Some(Cmd::FlowEnable(v::FlowEnable {
                expected_team_version: 1,
                statement: Some(s),
            })),
            ..Default::default()
        };
        hub.shared_flow_command(&enable, "owner", now)
            .unwrap()
            .unwrap();
        let hint = hub.personal_hint("owner");
        assert!(hub.drive_shared_flows(now) >= 3, "take and both messages");
        let got = page(&hub, "owner");
        assert_eq!(
            texts(&got),
            vec![(
                "p".to_string(),
                "t-1".to_string(),
                "triage".to_string(),
                TEXT.to_string()
            )]
        );
        assert!(
            hub.personal_hint("owner") > hint,
            "the owner's windows read again"
        );
        assert!(texts(&page(&hub, "lead")).is_empty());
    }
}
