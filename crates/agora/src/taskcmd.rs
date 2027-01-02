//! `agora task checkpoint` and `agora task transfer` (ADR-0156 slice 3, t-3205 S9): a task's checkpoint, read, and the owner's hand-on
//! of a task at its holder's checkpoint, from the hub's machine as its owner (like `agora team`).
//!
//! - `agora task checkpoint TASK_ID --project PROJECT [--board MACHINE]`: the card as the hub's first snapshot (with what followed it at
//!   the same position) shows it: its holder, its checkpoint (the holder's own words, shown line by line under a fixed mark so they
//!   never read as this command's), the target's check when one ran, and the last hand-on. Read only.
//! - `agora task transfer TASK_ID --project PROJECT --to MACHINE/AGENT [--board MACHINE] [--id HEX]`: one `TaskTransfer` at the
//!   checkpoint's claim revision to the named agent's live run, under its durable identity (`AgentSnapshot.first_run_id`, never inferred
//!   from the current run). The id is printed before it is sent, so a lost answer is retried with `--id` and replays. Nothing is sent
//!   without a checkpoint at the current claim. Which board takes hand-ons is the board's to say: the shared board's refusal reads as
//!   "not yet", never as a broken hub (agora-ac N1).
//! - `agora task take-back TASK_ID --project PROJECT [--board MACHINE] [--claim N]` (t-3205 S6): one `TaskTakeBack` of a held task at
//!   its claim revision, so the card is open again and its holder is told to stop. Until the card carries its claim revision (S6b) the
//!   revision is `--claim`'s, else the card's checkpoint's, else its last hand-on's when that went to the holder now.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd, param_value::Value};
use agora_tui::client::{ClientError, Hub, Session, Update};

use crate::hubcli::{hub_dir, own_hub_addr, DEFAULT_LISTEN};

use crate::{Opts, Say};

/// How long the hub's answer may take.
const WAIT: Duration = Duration::from_secs(15);
/// How long a hand-on's answer may take: past the hub's own waits for it (40 s for the shared board's, 30 s for a machine's own board,
/// whose look, fetch and second look take up to 18 s on Windows, `agora_platform::GIT_LOOK_DEADLINE` and `GIT_FETCH_DEADLINE`), so
/// the person hears why rather than "no answer" while the task moves on afterwards.
const TRANSFER_WAIT: Duration = Duration::from_secs(45);
/// How long the hub may stay quiet before the snapshot is taken as whole (what did not fit follows it at once).
const SETTLE: Duration = Duration::from_millis(400);

/// A refusal of the command line, before anything is sent: a locale key and its arguments.
type Refusal = (&'static str, Vec<(&'static str, Arg)>);

/// `MACHINE/AGENT` as two non-empty words.
fn machine_agent(word: &str) -> Option<(&str, &str)> {
    word.split_once('/')
        .filter(|(node, agent)| !node.is_empty() && !agent.is_empty() && !agent.contains('/'))
}

/// A hand-on id as `--id` gives it: the 32 lowercase or uppercase hex characters a hand-on printed, not all zero.
fn parse_id(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    (id != [0; 16]).then_some(id)
}

fn hex(id: &[u8]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

fn fresh_id() -> Option<[u8; 16]> {
    let mut id = [0u8; 16];
    getrandom::getrandom(&mut id).ok()?;
    (id != [0; 16]).then_some(id)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Whole minutes from `from` to `to`, 0 when `to` is not later.
fn minutes(from: u64, to: u64) -> i64 {
    i64::try_from(to.saturating_sub(from) / 60_000).unwrap_or(i64::MAX)
}

fn num(n: u64) -> Arg {
    Arg::Num(i64::try_from(n).unwrap_or(i64::MAX))
}

/// The card `task_id` of `project` on `board` (a machine's own board, or the shared board when empty).
fn find_task<'a>(
    snapshot: &'a v1::Snapshot,
    project: &str,
    board: &str,
    task_id: &str,
) -> Option<&'a v1::TaskSnapshot> {
    snapshot.tasks.iter().find(|t| {
        t.task_id == task_id
            && t.local_board_node_id == board
            && agora_core::same_project(&t.project_id, project)
    })
}

fn not_found(project: &str, board: &str, task_id: &str) -> Refusal {
    let mut args = vec![("task", task_id.into()), ("project", project.into())];
    if board.is_empty() {
        (key!("cli-task-not-found-shared"), args)
    } else {
        args.push(("machine", board.into()));
        (key!("cli-task-not-found-board"), args)
    }
}

/// What `--id` and `--claim` ask for: a new hand-on (a fresh id, the claim from the card's checkpoint) or the repeat of one that was
/// sent (its printed id and claim), so the node replays its first answer.
#[derive(Clone, Copy)]
enum Attempt {
    New([u8; 16]),
    Repeat([u8; 16], u64),
}

/// The `TaskTransfer` for handing `task_id` on to `to` (`MACHINE/AGENT`), from what the owner's snapshot shows; a refusal when the
/// command line or the card cannot make one. A repeat is built from its printed id and claim, never from the card, which has changed
/// once the first request went through (the card then is the target's, with no checkpoint): only the target's first run and live run
/// come from the snapshot, and a target that stopped since is refused here (the first answer stands). Pure: the node and the hub check
/// everything again.
fn request(
    snapshot: &v1::Snapshot,
    project: &str,
    board: &str,
    task_id: &str,
    to: &str,
    attempt: Attempt,
) -> Result<v1::TaskTransfer, Refusal> {
    let Some((node, agent)) = machine_agent(to) else {
        return Err((key!("cli-bad-arguments"), Vec::new()));
    };
    // A machine's own board hands its tasks on to its own agents only.
    if !board.is_empty() && node != board {
        return Err((
            key!("cli-task-transfer-other-machine"),
            vec![("agent", to.into()), ("machine", board.into())],
        ));
    }
    let (id, claim_revision) = match attempt {
        Attempt::Repeat(id, claim) => (id, claim),
        Attempt::New(id) => {
            let task = find_task(snapshot, project, board, task_id)
                .ok_or_else(|| not_found(project, board, task_id))?;
            if task.done {
                return Err((
                    key!("cli-task-transfer-done-task"),
                    vec![("task", task_id.into())],
                ));
            }
            if task.claimed_by_agent_id.is_empty() {
                return Err((
                    key!("cli-task-transfer-open"),
                    vec![("task", task_id.into())],
                ));
            }
            if task.claimed_by_agent_id == to {
                return Err((
                    key!("cli-task-transfer-same-agent"),
                    vec![("agent", to.into()), ("task", task_id.into())],
                ));
            }
            // The board says which claim it holds; a checkpoint at another claim is not one (the node clears it with its claim).
            let Some(checkpoint) = task.checkpoint.as_ref() else {
                return Err((
                    key!("cli-task-transfer-no-checkpoint"),
                    vec![("task", task_id.into())],
                ));
            };
            (id, checkpoint.claim_revision)
        }
    };
    let named = snapshot.agents.iter().find(|a| {
        a.node_id == node
            && agora_hub::projection::split_key(&a.agent_id) == Some((node, agent))
            && agora_core::same_project(&a.project_id, project)
    });
    let Some(target) = named else {
        return Err((
            key!("cli-task-transfer-target-unknown"),
            vec![("agent", to.into()), ("project", project.into())],
        ));
    };
    if target.first_run_id.len() != 16 {
        return Err((
            key!("cli-task-transfer-target-unproven"),
            vec![("agent", to.into())],
        ));
    }
    if !target.running || target.run_id.len() != 16 {
        return Err(match attempt {
            Attempt::New(_) => (
                key!("cli-task-transfer-target-stopped"),
                vec![("agent", to.into())],
            ),
            Attempt::Repeat(..) => (
                key!("cli-task-transfer-repeat-stopped"),
                vec![("agent", to.into()), ("task", task_id.into())],
            ),
        });
    }
    Ok(v1::TaskTransfer {
        // The target's project as its node names it: the node matches it exactly (control/transfer.rs), and it stays the same on a
        // repeat (agora-ac).
        project_id: target.project_id.clone(),
        task_id: task_id.to_string(),
        transfer_id: id.to_vec(),
        claim_revision,
        target: Some(v1::TeamAgentIdentity {
            node_id: node.to_string(),
            agent_id: agent.to_string(),
            first_run_id: target.first_run_id.clone(),
        }),
        target_run_id: target.run_id.clone(),
        local_board_node_id: board.to_string(),
    })
}

/// The claim revision a Take back names: `--claim`, else the card's checkpoint's, else its last hand-on's when that went to the agent
/// holding it now (until the card carries its own claim revision, S6b). `None` when nothing shows it.
fn take_back_claim(task: &v1::TaskSnapshot, given: Option<u64>) -> Option<u64> {
    if given.is_some() {
        return given;
    }
    if let Some(c) = &task.checkpoint {
        return Some(c.claim_revision);
    }
    let holder = task.claimed_by_agent_id.as_str();
    task.last_transfer
        .as_ref()
        .filter(|t| {
            t.to_agent_id == holder
                || holder.rsplit_once('/').map(|(_, a)| a) == Some(t.to_agent_id.as_str())
        })
        .map(|t| t.claim_revision)
}

/// The `TaskTakeBack` of `task_id`, held now, at its claim revision; a refusal when the card is not held or shows no claim revision.
/// Pure: the board's writer checks the revision and the claim again.
fn take_back_request(
    snapshot: &v1::Snapshot,
    project: &str,
    board: &str,
    task_id: &str,
    claim: Option<u64>,
) -> Result<(v1::TaskTakeBack, String), Refusal> {
    let task = find_task(snapshot, project, board, task_id)
        .ok_or_else(|| not_found(project, board, task_id))?;
    if task.done {
        return Err((
            key!("cli-task-take-back-done-task"),
            vec![("task", task_id.into())],
        ));
    }
    if task.claimed_by_agent_id.is_empty() {
        return Err((
            key!("cli-task-take-back-open"),
            vec![("task", task_id.into())],
        ));
    }
    let Some(claim_revision) = take_back_claim(task, claim) else {
        return Err((
            key!("cli-task-take-back-no-claim"),
            vec![("task", task_id.into())],
        ));
    };
    Ok((
        v1::TaskTakeBack {
            // The project as the board names it: its writer matches it exactly.
            project_id: task.project_id.clone(),
            task_id: task_id.to_string(),
            claim_revision,
            local_board_node_id: board.to_string(),
        },
        task.claimed_by_agent_id.clone(),
    ))
}

/// A session with the hub this machine runs, as its owner (its token and CA in the hub's folder).
fn connect(say: &Say, o: &Opts) -> Result<Session, ExitCode> {
    let dir = hub_dir(o);
    let file = |name: &str, max: u64| {
        agora_platform::read_small_regular_file_no_follow(&dir.join(name), max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let (Some(token), Some(ca_pem)) = (file("token", 4096), file("ca.pem", 64 * 1024)) else {
        say.err(
            key!("cli-task-no-hub"),
            &[("dir", dir.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    };
    let addr = own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    Session::connect(&Hub { addr, ca_pem }, token.trim()).map_err(|e| {
        let reason = match e {
            ClientError::Unreachable | ClientError::NoRoute => "unreachable",
            ClientError::Refused => "refused",
            ClientError::TooMany => "too_many",
        };
        say.err(
            key!("cli-task-hub-unreachable"),
            &[("reason", reason.into())],
        );
        ExitCode::from(1)
    })
}

/// The hub's first snapshot with what followed it at its own position (the cards that did not fit in its frame); `None` when the hub
/// sent none in time.
fn whole_snapshot(session: &mut Session) -> Option<v1::Snapshot> {
    let mut snapshot = crate::teamcmd::first_snapshot(session)?;
    let start = Instant::now();
    loop {
        match session.next(SETTLE) {
            Update::Snapshot(s) => snapshot = *s,
            Update::Closed => return None,
            Update::Quiet => break,
            Update::Changed => {}
        }
        if start.elapsed() > WAIT {
            break;
        }
    }
    Some(session.with_overflow(&snapshot).into_owned())
}

fn refuse(say: &Say, (id, args): Refusal) -> ExitCode {
    say.err(id, &args);
    if id == key!("cli-bad-arguments") {
        say.usage_error();
        return ExitCode::from(2);
    }
    if id == key!("cli-task-bad-id") {
        return ExitCode::from(2);
    }
    ExitCode::from(1)
}

fn reach_word(reach: i32) -> &'static str {
    match v1::TaskCheckpointReach::try_from(reach) {
        Ok(v1::TaskCheckpointReach::Reachable) => "reachable",
        Ok(v1::TaskCheckpointReach::NotReachable) => "not_reachable",
        _ => "not_checked",
    }
}

/// The checkpoint: the holder's words line by line under a fixed mark, its refs, and the target's check when one ran.
fn show_checkpoint(say: &Say, c: &v1::TaskCheckpoint, now: u64) {
    say.out(
        key!("cli-task-checkpoint"),
        &[
            ("holder", c.holder_agent_id.as_str().into()),
            ("claim", num(c.claim_revision)),
            ("age", minutes(c.written_at_ms, now).into()),
        ],
    );
    for line in c.summary.lines() {
        say.out(key!("cli-task-checkpoint-line"), &[("line", line.into())]);
    }
    if !c.commits.is_empty() {
        say.out(
            key!("cli-task-checkpoint-commits"),
            &[("commits", c.commits.join(", ").into())],
        );
    }
    if !c.branch.is_empty() {
        say.out(
            key!("cli-task-checkpoint-branch"),
            &[("branch", c.branch.as_str().into())],
        );
    }
    if !c.paths.is_empty() {
        say.out(
            key!("cli-task-checkpoint-paths"),
            &[("paths", c.paths.join(", ").into())],
        );
    }
    match &c.check {
        Some(check) => say.out(
            key!("cli-task-checkpoint-check"),
            &[
                ("reach", reach_word(check.reach).into()),
                ("machine", check.node_id.as_str().into()),
                ("missing", check.missing.as_str().into()),
                ("age", minutes(check.checked_at_ms, now).into()),
                (
                    "released",
                    (if c.leases_released { "yes" } else { "no" }).into(),
                ),
            ],
        ),
        None => say.out(key!("cli-task-checkpoint-unchecked"), &[]),
    }
}

fn show_transfer(say: &Say, t: &v1::TaskTransferRecord, now: u64) {
    let common = |mut args: Vec<(&'static str, Arg)>| {
        args.extend([
            ("from", t.from_agent_id.as_str().into()),
            ("to", t.to_agent_id.as_str().into()),
            ("age", minutes(t.at_ms, now).into()),
            ("claim", num(t.claim_revision)),
        ]);
        args
    };
    match t.by.strip_prefix("leader:") {
        // A node's own board keeps no owner's user id (it knows the owner's signing device only): the line names none.
        Some(leader) if t.for_owner.is_empty() => say.out(
            key!("cli-task-last-transfer-leader-node"),
            &common(vec![("leader", leader.into())]),
        ),
        Some(leader) => say.out(
            key!("cli-task-last-transfer-leader"),
            &common(vec![
                ("leader", leader.into()),
                ("owner", t.for_owner.as_str().into()),
            ]),
        ),
        None => say.out(key!("cli-task-last-transfer-owner"), &common(Vec::new())),
    }
}

/// `agora task checkpoint TASK_ID --project PROJECT [--board MACHINE]`.
pub(crate) fn checkpoint(say: &Say, o: &Opts) -> ExitCode {
    let ([task_id], Some(project)) = (o.positional.as_slice(), &o.project) else {
        return refuse(say, (key!("cli-bad-arguments"), Vec::new()));
    };
    let board = o.board.as_deref().unwrap_or_default();
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = whole_snapshot(&mut session) else {
        say.err(
            key!("cli-task-hub-unreachable"),
            &[("reason", "no_snapshot".into())],
        );
        return ExitCode::from(1);
    };
    let Some(task) = find_task(&snapshot, project, board, task_id) else {
        return refuse(say, not_found(project, board, task_id));
    };
    let now = now_ms();
    let title: Arg = task.title.as_str().into();
    match (task.done, task.claimed_by_agent_id.as_str()) {
        (true, _) => say.out(
            key!("cli-task-title-done"),
            &[("task", task_id.as_str().into()), ("title", title)],
        ),
        (false, "") => say.out(
            key!("cli-task-title-open"),
            &[("task", task_id.as_str().into()), ("title", title)],
        ),
        (false, holder) => say.out(
            key!("cli-task-title-held"),
            &[
                ("task", task_id.as_str().into()),
                ("title", title),
                ("holder", holder.into()),
            ],
        ),
    }
    match task.checkpoint.as_ref() {
        Some(c) => show_checkpoint(say, c, now),
        None => say.out(key!("cli-task-no-checkpoint"), &[]),
    }
    if let Some(t) = &task.last_transfer {
        show_transfer(say, t, now);
    }
    ExitCode::SUCCESS
}

/// What a refusal of the hub or the board means for this command, when it says more than the code's own sentence.
fn transfer_refusal(e: &v1::ErrorInfo, board: &str, task_id: &str, to: &str) -> Option<Refusal> {
    if agora_tui::not_relayed(e) {
        return Some((key!("tui-not-relayed"), Vec::new()));
    }
    if agora_tui::outcome_uncertain(&e.code) {
        return Some((key!("cli-task-uncertain"), Vec::new()));
    }
    let param = |name: &str| match e.params.get(name).and_then(|p| p.value.as_ref()) {
        Some(Value::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    match (e.code.as_str(), param("field")) {
        ("protocol.capability_missing", _) if board.is_empty() => {
            Some((key!("cli-task-transfer-shared-not-yet"), Vec::new()))
        }
        ("protocol.capability_missing", _) => Some((
            key!("cli-task-transfer-machine-not-yet"),
            vec![("machine", board.into())],
        )),
        ("protocol.invalid_message", Some("claim_revision")) => Some((
            key!("cli-task-transfer-stale"),
            vec![("task", task_id.into())],
        )),
        ("protocol.invalid_message", Some("target" | "target_run_id")) => Some((
            key!("cli-task-transfer-target-gone"),
            vec![("agent", to.into())],
        )),
        _ => None,
    }
}

/// `agora task transfer TASK_ID --project PROJECT --to MACHINE/AGENT [--board MACHINE] [--id HEX]`.
pub(crate) fn transfer(say: &Say, o: &Opts) -> ExitCode {
    let ([task_id], Some(project), Some(to)) = (o.positional.as_slice(), &o.project, &o.to) else {
        return refuse(say, (key!("cli-bad-arguments"), Vec::new()));
    };
    if machine_agent(to).is_none() {
        return refuse(say, (key!("cli-bad-arguments"), Vec::new()));
    }
    let attempt = match (o.id.as_deref(), o.claim) {
        (Some(given), Some(claim)) => match parse_id(given) {
            Some(id) => Attempt::Repeat(id, claim),
            None => return refuse(say, (key!("cli-task-bad-id"), Vec::new())),
        },
        // A repeat names the claim it was sent at, and a claim belongs to a repeat.
        (Some(_), None) | (None, Some(_)) => {
            return refuse(say, (key!("cli-bad-arguments"), Vec::new()))
        }
        (None, None) => match fresh_id() {
            Some(id) => Attempt::New(id),
            None => {
                say.err(
                    key!("cli-hub-failed"),
                    &[("reason", say.text(key!("cli-reason-no-random"), &[]).into())],
                );
                return ExitCode::from(1);
            }
        },
    };
    let board = o.board.as_deref().unwrap_or_default();
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = whole_snapshot(&mut session) else {
        say.err(
            key!("cli-task-hub-unreachable"),
            &[("reason", "no_snapshot".into())],
        );
        return ExitCode::from(1);
    };
    if !session.supports(agora_protocol::handshake::TASK_TRANSFER_V1) {
        say.err(key!("cli-task-transfer-not-supported"), &[]);
        return ExitCode::from(1);
    }
    let t = match request(&snapshot, project, board, task_id, to, attempt) {
        Ok(t) => t,
        Err(refusal) => return refuse(say, refusal),
    };
    let id = hex(&t.transfer_id);
    match attempt {
        Attempt::New(_) => {
            let holder = find_task(&snapshot, project, board, task_id)
                .map(|task| task.claimed_by_agent_id.clone())
                .unwrap_or_default();
            say.out(
                key!("cli-task-transfer-plan"),
                &[
                    ("task", task_id.as_str().into()),
                    ("agent", to.as_str().into()),
                    ("holder", holder.as_str().into()),
                    ("claim", num(t.claim_revision)),
                    ("id", id.as_str().into()),
                ],
            );
            say.out(key!("cli-task-transfer-stays"), &[]);
        }
        Attempt::Repeat(..) => say.out(
            key!("cli-task-transfer-repeat"),
            &[
                ("task", task_id.as_str().into()),
                ("agent", to.as_str().into()),
                ("claim", num(t.claim_revision)),
                ("id", id.as_str().into()),
            ],
        ),
    }
    match session.command_info("", Cmd::TaskTransfer(t), TRANSFER_WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskTransfer(done)),
        }) => {
            say.out(
                if done.replayed {
                    key!("cli-task-transfer-replayed")
                } else {
                    key!("cli-task-transfer-done")
                },
                &[
                    ("task", task_id.as_str().into()),
                    ("agent", to.as_str().into()),
                    ("claim", num(done.claim_revision)),
                ],
            );
            // A replay carries no checkpoint: the first answer had it.
            if let Some(check) = done.checkpoint.as_ref().and_then(|c| c.check.as_ref()) {
                say.out(
                    key!("cli-task-checkpoint-check"),
                    &[
                        ("reach", reach_word(check.reach).into()),
                        ("machine", check.node_id.as_str().into()),
                        ("missing", check.missing.as_str().into()),
                        ("age", minutes(check.checked_at_ms, now_ms()).into()),
                        ("released", "yes".into()),
                    ],
                );
            }
            ExitCode::SUCCESS
        }
        Ok(_) => {
            say.err(
                key!("cli-hub-failed"),
                &[(
                    "reason",
                    say.text(key!("cli-reason-unexpected-answer"), &[]).into(),
                )],
            );
            ExitCode::from(1)
        }
        Err(e) => {
            match transfer_refusal(&e, board, task_id, to) {
                Some((id, args)) => say.err(id, &args),
                None => say.remote_error(&e),
            }
            ExitCode::from(1)
        }
    }
}

/// What a refusal of a Take back means for this command, when it says more than the code's own sentence.
fn take_back_refusal(e: &v1::ErrorInfo, board: &str, task_id: &str) -> Option<Refusal> {
    if agora_tui::not_relayed(e) {
        return Some((key!("tui-not-relayed"), Vec::new()));
    }
    if agora_tui::outcome_uncertain(&e.code) {
        return Some((key!("cli-task-uncertain"), Vec::new()));
    }
    let field = match e.params.get("field").and_then(|p| p.value.as_ref()) {
        Some(Value::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    match (e.code.as_str(), field) {
        ("protocol.capability_missing", _) if !board.is_empty() => Some((
            key!("cli-task-take-back-machine-not-yet"),
            vec![("machine", board.into())],
        )),
        ("protocol.invalid_message", Some("claim_revision")) => Some((
            key!("cli-task-take-back-stale"),
            vec![("task", task_id.into())],
        )),
        ("protocol.invalid_message", Some("task_state")) => Some((
            key!("cli-task-take-back-not-held"),
            vec![("task", task_id.into())],
        )),
        _ => None,
    }
}

/// `agora task take-back TASK_ID --project PROJECT [--board MACHINE] [--claim N]`.
pub(crate) fn take_back(say: &Say, o: &Opts) -> ExitCode {
    let ([task_id], Some(project), None, None) =
        (o.positional.as_slice(), &o.project, &o.to, &o.id)
    else {
        return refuse(say, (key!("cli-bad-arguments"), Vec::new()));
    };
    let board = o.board.as_deref().unwrap_or_default();
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = whole_snapshot(&mut session) else {
        say.err(
            key!("cli-task-hub-unreachable"),
            &[("reason", "no_snapshot".into())],
        );
        return ExitCode::from(1);
    };
    // The shared board's Take back is the hub's own; a machine's own board takes it under the hand-on capability.
    if !board.is_empty() && !session.supports(agora_protocol::handshake::TASK_TRANSFER_V1) {
        say.err(key!("cli-task-take-back-not-supported"), &[]);
        return ExitCode::from(1);
    }
    let (take, holder) = match take_back_request(&snapshot, project, board, task_id, o.claim) {
        Ok(t) => t,
        Err(refusal) => return refuse(say, refusal),
    };
    say.out(
        key!("cli-task-take-back-plan"),
        &[
            ("task", task_id.as_str().into()),
            ("holder", holder.as_str().into()),
            ("claim", num(take.claim_revision)),
        ],
    );
    match session.command_info("", Cmd::TaskTakeBack(take), WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(_)),
        }) => {
            say.out(
                key!("cli-task-take-back-done"),
                &[
                    ("task", task_id.as_str().into()),
                    ("holder", holder.as_str().into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Ok(_) => {
            say.err(
                key!("cli-hub-failed"),
                &[(
                    "reason",
                    say.text(key!("cli-reason-unexpected-answer"), &[]).into(),
                )],
            );
            ExitCode::from(1)
        }
        Err(e) => {
            match take_back_refusal(&e, board, task_id) {
                Some((id, args)) => say.err(id, &args),
                None => say.remote_error(&e),
            }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const ID: [u8; 16] = [7; 16];

    fn snapshot() -> v1::Snapshot {
        let agent = |id: &str, running: bool| v1::AgentSnapshot {
            agent_id: format!("lap/{id}"),
            node_id: "lap".into(),
            project_id: "p".into(),
            running,
            run_id: if running { vec![2; 16] } else { Vec::new() },
            first_run_id: vec![1; 16],
            ..Default::default()
        };
        v1::Snapshot {
            tasks: vec![
                v1::TaskSnapshot {
                    task_id: "t-1".into(),
                    project_id: "p".into(),
                    title: "Parser".into(),
                    claimed_by_agent_id: "lap/a".into(),
                    local_board_node_id: "lap".into(),
                    checkpoint: Some(v1::TaskCheckpoint {
                        summary: "parser done".into(),
                        claim_revision: 4,
                        holder_agent_id: "a".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                // The same id on the shared board, held, with no checkpoint yet.
                v1::TaskSnapshot {
                    task_id: "t-1".into(),
                    project_id: "p".into(),
                    claimed_by_agent_id: "lap/a".into(),
                    ..Default::default()
                },
                v1::TaskSnapshot {
                    task_id: "t-2".into(),
                    project_id: "p".into(),
                    local_board_node_id: "lap".into(),
                    ..Default::default()
                },
            ],
            agents: vec![
                agent("a", true),
                agent("b", true),
                agent("c", false),
                v1::AgentSnapshot {
                    first_run_id: Vec::new(),
                    ..agent("d", true)
                },
                v1::AgentSnapshot {
                    project_id: "q".into(),
                    ..agent("e", true)
                },
            ],
            ..Default::default()
        }
    }

    fn refused(board: &str, task: &str, to: &str) -> &'static str {
        request(&snapshot(), "p", board, task, to, Attempt::New(ID))
            .unwrap_err()
            .0
    }

    #[test]
    fn a_hand_on_names_the_checkpoints_claim_and_the_targets_runs() {
        let t = request(&snapshot(), "p", "lap", "t-1", "lap/b", Attempt::New(ID)).unwrap();
        assert_eq!(t.claim_revision, 4);
        assert_eq!(t.transfer_id, ID.to_vec());
        assert_eq!(t.local_board_node_id, "lap");
        assert_eq!(t.target_run_id, vec![2; 16]);
        let target = t.target.unwrap();
        assert_eq!(
            (
                target.node_id.as_str(),
                target.agent_id.as_str(),
                target.first_run_id
            ),
            ("lap", "b", vec![1; 16])
        );
    }

    #[test]
    fn the_project_is_named_as_the_targets_node_names_it() {
        // The node matches the project exactly; a `--project` typed in another form names the same project.
        let mut s = snapshot();
        let node_form = "github.com/Acme/Shop#0123456789abcdef0123456789abcdef01234567";
        for t in &mut s.tasks {
            t.project_id = node_form.into();
        }
        for a in &mut s.agents {
            a.project_id = node_form.into();
        }
        let t = request(
            &s,
            "github.com/acme/shop#0123456789abcdef0123456789abcdef01234567",
            "lap",
            "t-1",
            "lap/b",
            Attempt::New(ID),
        )
        .unwrap();
        assert_eq!(t.project_id, node_form);
        let again = request(
            &s,
            "github.com/acme/shop#0123456789abcdef0123456789abcdef01234567",
            "lap",
            "t-1",
            "lap/b",
            Attempt::Repeat(ID, 4),
        )
        .unwrap();
        assert_eq!(again, t);
    }

    #[test]
    fn nothing_is_sent_without_a_checkpoint_or_a_running_proven_target() {
        // The shared board's card has no checkpoint (the hub's board gives one in S8).
        assert_eq!(
            refused("", "t-1", "lap/b"),
            "cli-task-transfer-no-checkpoint"
        );
        assert_eq!(refused("lap", "t-2", "lap/b"), "cli-task-transfer-open");
        assert_eq!(refused("lap", "t-9", "lap/b"), "cli-task-not-found-board");
        assert_eq!(refused("", "t-9", "lap/b"), "cli-task-not-found-shared");
        assert_eq!(
            refused("lap", "t-1", "lap/a"),
            "cli-task-transfer-same-agent"
        );
        assert_eq!(
            refused("lap", "t-1", "desk/b"),
            "cli-task-transfer-other-machine"
        );
        assert_eq!(
            refused("lap", "t-1", "lap/z"),
            "cli-task-transfer-target-unknown"
        );
        assert_eq!(
            refused("lap", "t-1", "lap/e"),
            "cli-task-transfer-target-unknown"
        );
        assert_eq!(
            refused("lap", "t-1", "lap/c"),
            "cli-task-transfer-target-stopped"
        );
        assert_eq!(
            refused("lap", "t-1", "lap/d"),
            "cli-task-transfer-target-unproven"
        );
        for bad in ["b", "lap/", "/b", "lap/b/c"] {
            assert_eq!(refused("lap", "t-1", bad), "cli-bad-arguments", "{bad}");
        }
        let mut done = snapshot();
        done.tasks[0].done = true;
        assert_eq!(
            request(&done, "p", "lap", "t-1", "lap/b", Attempt::New(ID))
                .unwrap_err()
                .0,
            "cli-task-transfer-done-task"
        );
    }

    /// agora-ac F1: after a hand-on went through with its answer lost, the card is the target's and has no checkpoint; the repeat with
    /// the printed id and claim is still the very same request, so the node replays its first answer.
    #[test]
    fn a_repeat_after_the_move_is_the_same_request() {
        let first = request(&snapshot(), "p", "lap", "t-1", "lap/b", Attempt::New(ID)).unwrap();
        let mut after = snapshot();
        after.tasks[0].claimed_by_agent_id = "lap/b".into();
        after.tasks[0].checkpoint = None;
        let repeat = Attempt::Repeat(ID, first.claim_revision);
        assert_eq!(
            request(&after, "p", "lap", "t-1", "lap/b", repeat).unwrap(),
            first
        );
        // Even with the card gone from what the window sees.
        after.tasks.clear();
        assert_eq!(
            request(&after, "p", "lap", "t-1", "lap/b", repeat).unwrap(),
            first
        );
        // A target that stopped since: the first answer stands, nothing is sent.
        assert_eq!(
            request(&after, "p", "lap", "t-1", "lap/c", Attempt::Repeat(ID, 4))
                .unwrap_err()
                .0,
            "cli-task-transfer-repeat-stopped"
        );
        assert_eq!(
            request(&after, "p", "lap", "t-1", "desk/b", repeat)
                .unwrap_err()
                .0,
            "cli-task-transfer-other-machine"
        );
    }

    #[test]
    fn a_hand_on_id_is_32_hex_characters_and_never_zero() {
        assert_eq!(parse_id(&"0a".repeat(16)), Some([10; 16]));
        assert_eq!(parse_id(&"0A".repeat(16)), Some([10; 16]));
        assert_eq!(parse_id(&hex(&ID)), Some(ID));
        for bad in [
            "",
            "0a",
            &"0".repeat(32),
            &"0g".repeat(16),
            &"0a".repeat(17),
            "+a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
        ] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn lost_task_replies_ask_for_a_board_check() {
        let e = v1::ErrorInfo {
            code: "node.timeout".into(),
            ..Default::default()
        };
        assert_eq!(
            transfer_refusal(&e, "", "t-1", "m/a").unwrap().0,
            "cli-task-uncertain"
        );
        assert_eq!(
            take_back_refusal(&e, "", "t-1").unwrap().0,
            "cli-task-uncertain"
        );
    }

    #[test]
    fn the_shared_boards_refusal_reads_as_not_yet() {
        let error = |code: &str, field: Option<&str>| v1::ErrorInfo {
            code: code.into(),
            params: field
                .map(|f| {
                    [(
                        "field".to_string(),
                        v1::ParamValue {
                            value: Some(Value::Str(f.into())),
                        },
                    )]
                    .into()
                })
                .unwrap_or_default(),
        };
        let say = |e: v1::ErrorInfo, board: &str| {
            transfer_refusal(&e, board, "t-1", "lap/b").map(|r| r.0)
        };
        assert_eq!(
            say(error("protocol.capability_missing", None), ""),
            Some("cli-task-transfer-shared-not-yet")
        );
        assert_eq!(
            say(error("protocol.capability_missing", None), "lap"),
            Some("cli-task-transfer-machine-not-yet")
        );
        assert_eq!(
            say(
                error("protocol.invalid_message", Some("claim_revision")),
                "lap"
            ),
            Some("cli-task-transfer-stale")
        );
        assert_eq!(
            say(
                error("protocol.invalid_message", Some("target_run_id")),
                "lap"
            ),
            Some("cli-task-transfer-target-gone")
        );
        assert_eq!(say(error("task.leases_held", None), "lap"), None);
        assert_eq!(say(error("task.transfer_reused", None), "lap"), None);
        assert_eq!(
            say(error("protocol.invalid_message", Some("project_id")), "lap"),
            None
        );
    }

    #[test]
    fn a_take_back_names_the_held_cards_claim_and_its_board() {
        let (t, holder) = take_back_request(&snapshot(), "p", "lap", "t-1", None).unwrap();
        assert_eq!(
            (
                t.project_id.as_str(),
                t.task_id.as_str(),
                t.claim_revision,
                t.local_board_node_id.as_str(),
                holder.as_str()
            ),
            ("p", "t-1", 4, "lap", "lap/a")
        );
        // `--claim` wins: the owner read it elsewhere (until the card carries it, S6b).
        assert_eq!(
            take_back_request(&snapshot(), "p", "lap", "t-1", Some(9))
                .unwrap()
                .0
                .claim_revision,
            9
        );
        // The shared board's card has no checkpoint: only `--claim` names its claim.
        assert_eq!(
            take_back_request(&snapshot(), "p", "", "t-1", None)
                .unwrap_err()
                .0,
            "cli-task-take-back-no-claim"
        );
        assert_eq!(
            take_back_request(&snapshot(), "p", "", "t-1", Some(2))
                .unwrap()
                .0
                .local_board_node_id,
            ""
        );
        assert_eq!(
            take_back_request(&snapshot(), "p", "lap", "t-2", Some(1))
                .unwrap_err()
                .0,
            "cli-task-take-back-open"
        );
        assert_eq!(
            take_back_request(&snapshot(), "p", "lap", "t-9", None)
                .unwrap_err()
                .0,
            "cli-task-not-found-board"
        );
        let mut done = snapshot();
        done.tasks[0].done = true;
        assert_eq!(
            take_back_request(&done, "p", "lap", "t-1", None)
                .unwrap_err()
                .0,
            "cli-task-take-back-done-task"
        );
    }

    #[test]
    fn a_handed_on_card_is_taken_back_at_its_hand_ons_claim_and_no_other() {
        let mut s = snapshot();
        s.tasks[0].checkpoint = None;
        s.tasks[0].claimed_by_agent_id = "lap/b".into();
        s.tasks[0].last_transfer = Some(v1::TaskTransferRecord {
            from_agent_id: "lap/a".into(),
            to_agent_id: "lap/b".into(),
            claim_revision: 6,
            ..Default::default()
        });
        assert_eq!(
            take_back_request(&s, "p", "lap", "t-1", None)
                .unwrap()
                .0
                .claim_revision,
            6
        );
        // A hand-on to another agent says nothing of the claim the holder has now.
        s.tasks[0].claimed_by_agent_id = "lap/c".into();
        assert_eq!(
            take_back_request(&s, "p", "lap", "t-1", None)
                .unwrap_err()
                .0,
            "cli-task-take-back-no-claim"
        );
    }

    #[test]
    fn a_take_backs_refusals_say_what_moved() {
        let error = |code: &str, field: Option<&str>| v1::ErrorInfo {
            code: code.into(),
            params: field
                .map(|f| {
                    [(
                        "field".to_string(),
                        v1::ParamValue {
                            value: Some(Value::Str(f.into())),
                        },
                    )]
                    .into()
                })
                .unwrap_or_default(),
        };
        let say = |e: v1::ErrorInfo, board: &str| take_back_refusal(&e, board, "t-1").map(|r| r.0);
        assert_eq!(
            say(
                error("protocol.invalid_message", Some("claim_revision")),
                "lap"
            ),
            Some("cli-task-take-back-stale")
        );
        assert_eq!(
            say(error("protocol.invalid_message", Some("task_state")), ""),
            Some("cli-task-take-back-not-held")
        );
        assert_eq!(
            say(error("protocol.capability_missing", None), "lap"),
            Some("cli-task-take-back-machine-not-yet")
        );
        // The shared board's Take back is the hub's own: its refusals keep their own sentences.
        assert_eq!(say(error("protocol.capability_missing", None), ""), None);
        assert_eq!(say(error("auth.forbidden", None), "lap"), None);
    }
}
