//! ADR-0210 section 4: the stop of a pause, one agent after the other, helpers before the agents that started them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_protocol::v1::{self, AgentsPauseAfterRestart as After};
use agora_protocol::{Error, ErrorCode};

use super::actions::{capability_missing, invalid};
use super::execute::{resume_paused, stopped_on_request, wait_while_starting};
use super::ControlContext;
use crate::pause::{covers, Gone, Pause, Phase, Refused, Row, Scope};
use crate::pause_run::{Ask, PauseRun, Person, Resume, Stop};

/// The longest time a pause may wait, and the most one "wait longer" may add.
const WAIT_MAX_MS: u64 = 2 * 60 * 60 * 1000;
/// The longest text to the agents, in bytes.
const TEXT_MAX: usize = 4096;

/// Whether the request is one this node carries out, told by the request alone and so before its nonce is spent and before anybody is
/// told. Gives what is to happen after a restart; [`After::Unspecified`]: the machine's setting.
pub(crate) fn check_pause(p: &v1::AgentsPause) -> Result<After, Error> {
    check_id(&p.pause_id)?;
    for (text, field) in [(&p.message, "message"), (&p.off_message, "off_message")] {
        if text.trim().is_empty() || text.len() > TEXT_MAX || text.contains('\0') {
            return Err(invalid(field));
        }
    }
    check_wait(p.wait_ms)?;
    let after = After::try_from(p.after_restart).map_err(|_| invalid("after_restart"))?;
    if p.save_setting && after == After::Unspecified {
        return Err(invalid("after_restart"));
    }
    Ok(after)
}

pub(super) fn check_wait(wait_ms: u64) -> Result<Duration, Error> {
    if wait_ms == 0 || wait_ms > WAIT_MAX_MS {
        return Err(invalid("wait_ms"));
    }
    Ok(Duration::from_millis(wait_ms))
}

pub(crate) fn check_id(id: &str) -> Result<(), Error> {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    if id.is_empty() || id.len() > 64 || !id.bytes().all(known) {
        return Err(invalid("pause_id"));
    }
    Ok(())
}

/// The agents a preview or an answer names at most.
const ROWS_MAX: usize = 512;
const HELPERS_MAX: usize = 8;

/// `<data>/after-pause`: `go-on` when the person said so for every pause of this machine; anything else, and no file, is "wait".
const SETTING_FILE: &str = "after-pause";
const GO_ON: &str = "go-on";

fn setting(data: &Path) -> bool {
    std::fs::read_to_string(data.join(SETTING_FILE)).is_ok_and(|s| s.trim() == GO_ON)
}

fn save_setting(data: &Path, go_on: bool) -> std::io::Result<()> {
    let word = if go_on { GO_ON } else { "wait" };
    agora_platform::write_private(&data.join(SETTING_FILE), format!("{word}\n").as_bytes())
}

/// Why paused agents cannot go on by themselves here (`AgentsPausePreviewResult.go_on_refused`); empty: they can.
fn go_on_refused(data: &Path) -> &'static str {
    let policy = crate::daemon::read_policy(&data.join(crate::daemon::POLICY_FILE));
    if policy.resume.no_after_pause {
        "policy"
    } else if agora_platform::boot_id().is_none() {
        "restart_unknown"
    } else {
        ""
    }
}

fn data(ctx: &ControlContext) -> Result<&Path, Error> {
    let missing = || capability_missing(agora_protocol::handshake::AGENTS_PAUSE_V1);
    ctx.pauses_data.as_deref().ok_or_else(missing)
}

fn gone(_: Gone) -> Error {
    Error::new(ErrorCode::AgentPauseGone)
}

/// One agent a pause would cover.
struct Covered {
    id: AgentId,
    kind: String,
}

/// The agents that run or start in the project (empty: on the machine), and the project's id as this node spells it.
fn covered(ctx: &ControlContext, project: &str) -> (Scope, Vec<Covered>) {
    let sup = ctx.sup();
    let views = sup.list();
    let scope = (!project.is_empty()).then(|| {
        let same =
            |v: &&crate::supervisor::AgentView| agora_core::same_project(project, &v.project);
        let here = views.iter().find(same);
        here.map_or(project, |v| v.project.as_str()).to_string()
    });
    let of: BTreeMap<&str, _> = views
        .iter()
        .map(|v| {
            let parent = v.parent.as_ref().map(AgentId::as_str);
            (v.id.as_str(), (v.project.as_str(), parent))
        })
        .collect();
    let agents = views
        .iter()
        .filter(|v| v.running || sup.still_starting(&v.id) || sup.live(&v.id))
        .filter(|v| covers(&scope, v.id.as_str(), |id| of.get(id).copied()))
        .map(|v| Covered {
            id: v.id.clone(),
            kind: v.kind.clone(),
        })
        .collect();
    (scope, agents)
}

/// The agents the ledger knows, whose project is `project` or who were started, over any number of helpers, by one of its agents: what a
/// pause of that project covers, so its Resume all brings back the same. By id.
fn of_project(ledger: &crate::ledger::Ledger, project: &str) -> BTreeSet<String> {
    let all = ledger.entries();
    let of: BTreeMap<&str, _> = all
        .iter()
        .map(|e| {
            let same = agora_core::same_project(project, &e.project_id);
            let its = if same { project } else { e.project_id.as_str() };
            let parent = Some(e.parent_agent_id.as_str()).filter(|p| !p.is_empty());
            (e.agent_id.as_str(), (its, parent))
        })
        .collect();
    let scope = Some(project.to_string());
    let ids = of.keys().copied();
    ids.filter(|id| covers(&scope, id, |id| of.get(id).copied()))
        .map(str::to_string)
        .collect()
}

/// Who a pause would cover. Nothing changes.
pub(super) fn preview(
    ctx: &ControlContext,
    p: &v1::AgentsPausePreview,
) -> Result<v1::AgentsPausePreviewResult, Error> {
    let data = data(ctx)?;
    let (_, agents) = covered(ctx, &p.project_id);
    let jobs = ctx.mesh.as_ref().map(|m| m.open_jobs()).unwrap_or_default();
    let mut rows: Vec<v1::AgentsPausePreviewRow> = agents
        .iter()
        .take(ROWS_MAX)
        .map(|a| {
            let id = a.id.as_str();
            let entry = ctx.ledger().and_then(|l| l.get(id));
            let (can_continue, waiting) = {
                let sup = ctx.sup();
                let again = entry.is_some_and(|e| sup.offers_resume(&e));
                (again, sup.adapter_queue(&a.id))
            };
            let mut elsewhere = match &ctx.spawn {
                Some(s) => s.helpers_elsewhere(&a.id),
                None => Vec::new(),
            };
            elsewhere.drain(..elsewhere.len().saturating_sub(HELPERS_MAX));
            v1::AgentsPausePreviewRow {
                agent_id: id.to_string(),
                can_continue,
                terminal: a.kind == crate::manifests::SHELL_KIND,
                jobs: jobs.get(id).copied().unwrap_or_default(),
                prompts_waiting: u32::try_from(waiting).unwrap_or(u32::MAX),
                helpers_elsewhere: elsewhere,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
    let refused = go_on_refused(data);
    let goes_on = setting(data) && refused.is_empty();
    Ok(v1::AgentsPausePreviewResult {
        rows,
        starts_by_itself: crate::login_service::starts_by_itself(data),
        after_restart: if goes_on { After::GoOn } else { After::Wait } as i32,
        go_on_refused: refused.to_string(),
    })
}

/// Opens the pause: the agents are told at the node's next look. The same id again is the same pause.
pub(super) fn pause(
    ctx: &ControlContext,
    p: &v1::AgentsPause,
) -> Result<v1::AgentsPauseChanged, Error> {
    let data = data(ctx)?;
    let after = check_pause(p)?;
    let wait = check_wait(p.wait_ms)?;
    let pauses = std::sync::Arc::clone(ctx.sup().pauses());
    // Also one that is over: whoever asks again learns how it ended, and no second pause begins.
    if pauses.phase(&p.pause_id).is_some() || pauses.end(&p.pause_id).is_some() {
        return again(ctx, &pauses, p);
    }
    let refused = go_on_refused(data);
    let go_on = match after {
        After::GoOn if refused == "policy" => {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "resume.after_pause")
                .with("node_id", ctx.node_id.as_str()));
        }
        After::GoOn if !refused.is_empty() => return Err(invalid("after_restart")),
        After::GoOn => true,
        After::Wait => false,
        // The setting may be older than the policy that forbids it now.
        After::Unspecified => setting(data) && refused.is_empty(),
    };
    let (scope, agents) = covered(ctx, &p.project_id);
    let ids: Vec<&str> = agents.iter().map(|a| a.id.as_str()).collect();
    let full = || {
        Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "paused_agents")
            .with("limit", crate::ledger::MAX_PAUSED as i64)
    };
    // Without the ledger nothing could bring them back.
    if !ctx.ledger().is_some_and(|l| l.pause_fits(&ids)) {
        return Err(full());
    }
    let ask = Ask {
        id: p.pause_id.clone(),
        scope,
        by: person(ctx, p.authorization.as_ref()),
        text: p.message.clone(),
        off_text: p.off_message.clone(),
        wait,
        go_on,
    };
    let opened = pauses.open(ask, Instant::now()).map_err(|r| match r {
        Refused::Open => Error::new(ErrorCode::AgentPauseOpen),
        Refused::TooMany => Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "pauses")
            .with("limit", crate::pause::MAX_PAUSES as i64),
    })?;
    if !opened {
        return again(ctx, &pauses, p);
    }
    if p.save_setting {
        if let Err(e) = save_setting(data, go_on) {
            // Operational log: the system's word. The person asked for both, so nobody is told of a pause that is only half of it.
            crate::log_line!(
                "pause {}: the setting was not kept: {}",
                p.pause_id,
                e.kind()
            );
            let _ = pauses.change(&p.pause_id, Pause::cancel);
            return Err(Error::new(ErrorCode::Internal).with("incident_id", SETTING_FILE));
        }
    }
    answer(ctx, &pauses, &p.pause_id, None)
}

/// The same request again. One that names another pause's id for another scope is told nothing of that pause.
fn again(
    ctx: &ControlContext,
    pauses: &PauseRun,
    p: &v1::AgentsPause,
) -> Result<v1::AgentsPauseChanged, Error> {
    let is = match answer(ctx, pauses, &p.pause_id, None) {
        Ok(is) => is,
        Err(gone) => pauses.end(&p.pause_id).ok_or(gone)?,
    };
    let (asked, its) = (p.project_id.as_str(), is.project_id.as_str());
    if asked == its || (!its.is_empty() && agora_core::same_project(asked, its)) {
        return Ok(is);
    }
    Err(Error::new(ErrorCode::AgentPauseOpen))
}

/// Who asked, as far as this node knows: it is told the device, and which devices are the owner's own. The local socket is the owner's.
fn person(ctx: &ControlContext, auth: Option<&v1::DirectoryAuthorization>) -> Person {
    let device = auth.map(|a| a.device_id.as_str());
    let grants = ctx.local_review_grants.as_ref();
    let owner = device.is_none_or(|d| grants.is_some_and(|g| g.is_owner_device(d)));
    let id = match device {
        Some(d) if !owner => format!("person:{d}"),
        _ => "person:owner".to_string(),
    };
    let known = agora_mesh::broker::person_sender(&id, "").is_some();
    Person {
        id: if known { id } else { "person:_".to_string() },
        name: String::new(),
    }
}

pub(super) fn change(
    ctx: &ControlContext,
    c: &v1::AgentsPauseChange,
) -> Result<v1::AgentsPauseChanged, Error> {
    use v1::AgentsPauseChangeKind as Kind;
    data(ctx)?;
    check_id(&c.pause_id)?;
    let pauses = std::sync::Arc::clone(ctx.sup().pauses());
    let done = match Kind::try_from(c.change) {
        Ok(Kind::WaitLonger) => {
            let more = check_wait(c.wait_ms)?;
            pauses.change(&c.pause_id, |p| p.wait_longer(more, Instant::now()))
        }
        Ok(Kind::StopNow) => pauses.change(&c.pause_id, Pause::stop_now),
        Ok(Kind::Cancel) => pauses.change(&c.pause_id, Pause::cancel),
        Ok(Kind::Unspecified) | Err(_) => return Err(invalid("change")),
    };
    done.map_err(gone)?;
    answer(ctx, &pauses, &c.pause_id, None)
}

/// "Resume all" of one pause, or of every pause with agents that wait in the project or on the machine. They come back in groups, after
/// the answer.
pub(super) fn resume(
    ctx: &ControlContext,
    r: &v1::AgentsResume,
) -> Result<v1::AgentsPauseChanged, Error> {
    data(ctx)?;
    if !r.pause_id.is_empty() {
        check_id(&r.pause_id)?;
    }
    let project = (!r.project_id.is_empty()).then_some(r.project_id.as_str());
    let agents = match (ctx.ledger(), project) {
        (Some(l), Some(p)) => Some(of_project(l, p)),
        _ => None,
    };
    let mut ids: Vec<String> = Vec::new();
    for e in ctx.ledger().map(|l| l.paused()).unwrap_or_default() {
        let its = agents.as_ref().is_none_or(|a| a.contains(&e.agent_id));
        let Some(id) = e.paused().map(|p| p.id.clone()).filter(|_| its) else {
            continue;
        };
        if (r.pause_id.is_empty() || r.pause_id == id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let pauses = std::sync::Arc::clone(ctx.sup().pauses());
    let mut out: Option<v1::AgentsPauseChanged> = None;
    for id in &ids {
        // One whose stop still runs is not finished: its agents are not all stopped yet.
        if pauses.phase(id) != Some(Phase::Paused) || pauses.ask_resume(id, project).is_err() {
            continue;
        }
        let Ok(is) = answer(ctx, &pauses, id, agents.as_ref()) else {
            continue;
        };
        match &mut out {
            None => out = Some(is),
            // Several at once: one answer without a pause's id.
            Some(all) => {
                *all = v1::AgentsPauseChanged {
                    project_id: r.project_id.clone(),
                    phase: is.phase,
                    rows: std::mem::take(&mut all.rows),
                    ..Default::default()
                };
                let room = ROWS_MAX.saturating_sub(all.rows.len());
                all.rows.extend(is.rows.into_iter().take(room));
            }
        }
    }
    out.ok_or_else(|| gone(Gone))
}

/// The pause as it is now; with `only`, no other agent of it is named.
fn answer(
    ctx: &ControlContext,
    pauses: &PauseRun,
    id: &str,
    only: Option<&BTreeSet<String>>,
) -> Result<v1::AgentsPauseChanged, Error> {
    let code = |_: &str, agent: &str| match ctx.ledger() {
        Some(l) => l.pause_code(agent),
        None => String::new(),
    };
    let mut is = pauses
        .view(id, code, Instant::now(), crate::daemon::now_ms())
        .ok_or_else(|| gone(Gone))?;
    if let Some(only) = only {
        is.rows.retain(|r| only.contains(&r.agent_id));
    }
    Ok(is)
}

/// A person's prompt reaches no agent whose stop has begun: it would be lost.
pub(super) fn takes_prompt(ctx: &ControlContext, agent: &str) -> Result<(), Error> {
    if ctx.sup().pauses().refuses_prompt(agent) {
        return Err(Error::new(ErrorCode::AgentPausing));
    }
    Ok(())
}

/// Stops the agents of `stop` and says each outcome to `pauses`. Once the node itself is stopping no further one is begun: those run on,
/// kept by the holder as at any node's stop, and the pause is not known any more.
pub(crate) fn stop_all(ctx: &ControlContext, pauses: &PauseRun, stop: &Stop) {
    let _end = AtEnd(|| pauses.finish(&stop.id, Instant::now()));
    let boot = agora_platform::boot_id().unwrap_or_default();
    let mut patience = Patience::default();
    // The agents above one that was not stopped: they run on with it, so no helper outlives the agent it works for.
    let mut keep = BTreeSet::new();
    for (agent, busy) in &stop.agents {
        let Some(_running) = ctx.admit() else {
            return;
        };
        if keep.contains(agent) {
            // Operational log, not UI text.
            crate::log_line!("pause {}: {agent} not stopped: its helper runs", stop.id);
            pauses.stopped(&stop.id, agent, Some(Row::NotStopped));
            continue;
        }
        let mark = crate::ledger::Pause {
            id: stop.id.clone(),
            go_on: stop.go_on,
            busy: *busy,
            boot: boot.clone(),
            code: String::new(),
        };
        let outcome = stop_one(ctx, agent, &mark, &mut patience);
        if outcome == Some(Row::NotStopped) {
            keep.extend(ctx.sup().parents_of(agent));
        }
        pauses.stopped(&stop.id, agent, outcome);
    }
}

/// How long a stop, or going on by itself, waits for the ledger's file while another program holds it: `each` for one agent, `left` for
/// all of them.
pub(super) struct Patience {
    pub each: Duration,
    pub left: Duration,
    pub held: fn(&std::io::Error) -> bool,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            each: Duration::from_secs(2),
            left: Duration::from_secs(10),
            held: agora_platform::file_held,
        }
    }
}

impl Patience {
    /// `write`, tried again while the file is held. No lock is held meanwhile.
    fn until_written(
        &mut self,
        ctx: &ControlContext,
        write: impl Fn() -> std::io::Result<bool>,
    ) -> std::io::Result<bool> {
        let start = Instant::now();
        let end = start + self.each.min(self.left);
        loop {
            let done = write();
            let again = matches!(&done, Err(e) if (self.held)(e)) && Instant::now() < end;
            if !again || !rest(ctx, Duration::from_millis(50)) {
                self.left = self.left.saturating_sub(start.elapsed());
                return done;
            }
        }
    }
}

/// Runs also when what it stands in panics, so no pause stays half done until the node starts again.
struct AtEnd<F: FnMut()>(F);

impl<F: FnMut()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// The mark is on disk before the agent's process ends, so a machine that fails in between never loses who was paused.
pub(super) fn stop_one(
    ctx: &ControlContext,
    agent: &str,
    mark: &crate::ledger::Pause,
    patience: &mut Patience,
) -> Option<Row> {
    let id = AgentId::new(agent);
    wait_while_starting(ctx, &id);
    // ADR-0202 decision 1: whoever reads "paused" may restart the machine, so an agent whose keeper does not answer is not said to be
    // stopped. It is asked first, with no lock held: the refusal below knows only a keeper that was found late before.
    let keeper = ctx.sup().keeper_of(&id);
    if let Some(keeper) = keeper {
        keeper.ask();
    }
    // Without a ledger nothing could bring it back.
    let Some(ledger) = ctx.ledger() else {
        return Some(Row::NotStopped);
    };
    let write = || ledger.pause_stop(agent, mark, crate::daemon::now_ms());
    match patience.until_written(ctx, write) {
        Ok(true) => {}
        // It ended, or a person's own stop is on its way.
        Ok(false) => return None,
        Err(e) => {
            // Operational log: the id and the system's word.
            crate::log_line!("pause {}: {agent} not stopped: {}", mark.id, e.kind());
            return Some(Row::NotStopped);
        }
    }
    // The lock is let go before the process ends (up to 6 s), as at a stop by hand.
    let stopped = ctx.sup().stop_unless_late(&id);
    match stopped {
        Ok((events, ending)) => {
            ending.finish();
            stopped_on_request(ctx, &id, &events);
        }
        Err(e) if ledger.get(agent).is_some_and(|e| !e.ended) => {
            let code = e.to_protocol().code;
            // Operational log: the id and the code.
            crate::log_line!("pause {}: {agent} not stopped: {}", mark.id, code.as_str());
            ledger.take_back_pause(agent, mark, crate::daemon::now_ms());
            return Some(Row::NotStopped);
        }
        Err(_) => {}
    }
    // One that ended by itself since the mark counts as paused too.
    ledger
        .get(agent)
        .is_some_and(|e| e.paused().is_some())
        .then_some(Row::Paused)
}

/// "Resume all": brings back the agents that still wait in the pause (of one project, when `what` names it), an agent before its helpers (by id), `at_once` of them and
/// then the next after `gap`. Each is tried once; one that is refused stays paused with the refusal's code. `carry_on`: the owner's
/// policy lets one that was in the middle of something get its kind's "carry on" sentence.
pub(crate) fn resume_all(
    ctx: &ControlContext,
    pauses: &PauseRun,
    what: &Resume,
    carry_on: bool,
    (at_once, gap): (usize, Duration),
) {
    let id = what.pause.as_str();
    let _end = AtEnd(|| pauses.resumed(id));
    let Some(ledger) = ctx.ledger() else {
        return;
    };
    // By itself: only whom the person said it for, on a later start of the machine than the one they were stopped on.
    let boot = agora_platform::boot_id().unwrap_or_default();
    let waits = |e: &crate::ledger::Entry| {
        let due = |p: &&crate::ledger::Pause| !what.by_itself || goes_on(p, &boot);
        let paused = e.paused().filter(|p| p.id == id).filter(due);
        paused.map(|p| p.busy)
    };
    let project = what.project.as_deref();
    let agents = project.map(|p| of_project(ledger, p));
    let mut all = ledger.paused();
    all.retain(|e| waits(e).is_some());
    all.retain(|e| agents.as_ref().is_none_or(|a| a.contains(&e.agent_id)));
    let mut brought = 0;
    let mut patience = Patience::default();
    for e in all {
        // One without a conversation is not part of it: a person starts it again.
        if e.session_id.is_empty() {
            continue;
        }
        if brought == at_once {
            brought = 0;
            if !rest(ctx, gap) {
                return;
            }
        }
        // As a command is: counted while it runs, and not begun once the node is stopping.
        let Some(_running) = ctx.admit() else {
            return;
        };
        // Meanwhile a person resumed it, or stopped or removed it for good.
        let Some(busy) = ledger.get(&e.agent_id).as_ref().and_then(waits) else {
            continue;
        };
        // t-17901: the owner may have forbidden it since the machine started (ADR-0210 section 5): the file is read again before each.
        if what.by_itself && forbidden_now(ledger) {
            // Operational log: the id.
            crate::log_line!(
                "pause {id}: going on by themselves is off now; the rest wait for a person"
            );
            return;
        }
        // The try is on disk before the start: a machine that fails in the middle does not try the same agent at every start.
        if what.by_itself {
            // Read again before each write too: a write that is tried again may meet the owner's "off" (agent-205's reading).
            let write = || {
                if forbidden_now(ledger) {
                    return Ok(false);
                }
                ledger.go_on_once(&e.agent_id, id, crate::daemon::now_ms())
            };
            match patience.until_written(ctx, write) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(err) => {
                    // Operational log: the id and the system's word.
                    crate::log_line!("pause {id}: {} waits on: {}", e.agent_id, err.kind());
                    continue;
                }
            }
        }
        ledger.set_pause_code(&e.agent_id, id, "");
        match resume_paused(ctx, &e.agent_id, id, carry_on && busy) {
            Ok(_) => brought += 1,
            Err(err) => {
                // Operational log: the id and the code.
                let code = err.code.as_str();
                crate::log_line!("pause {id}: {} not resumed: {code}", e.agent_id);
                ledger.set_pause_code(&e.agent_id, id, code);
            }
        }
    }
}

/// ADR-0210 section 5: the pauses with agents that go on by themselves at this start of the node: the person said so in advance, and the
/// machine was surely restarted since they were stopped. None where the owner's policy forbids it.
pub(crate) fn go_on_by_themselves(
    paused: &[crate::ledger::Entry],
    boot: Option<&str>,
    policy: &crate::daemon::Policy,
) -> std::collections::BTreeSet<String> {
    let boot = boot.filter(|_| !policy.resume.no_after_pause);
    let due = |p: &&crate::ledger::Pause| boot.is_some_and(|b| goes_on(p, b));
    let pauses = paused.iter().filter_map(crate::ledger::Entry::paused);
    pauses.filter(due).map(|p| p.id.clone()).collect()
}

/// Whether the owner's policy file forbids paused agents to go on by themselves, as it reads now.
fn forbidden_now(ledger: &crate::ledger::Ledger) -> bool {
    ledger.data_dir().is_some_and(|dir| {
        crate::daemon::read_policy(&dir.join(crate::daemon::POLICY_FILE))
            .resume
            .no_after_pause
    })
}

fn goes_on(p: &crate::ledger::Pause, boot: &str) -> bool {
    p.go_on && agora_platform::restarted_since(&p.boot, boot)
}

/// Waits; `false` once the node is stopping.
fn rest(ctx: &ControlContext, time: Duration) -> bool {
    let until = Instant::now() + time;
    while Instant::now() < until {
        if ctx.admit().is_none() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::AtEnd;
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn a_pause_is_ended_also_when_its_stop_or_resume_panics() {
        let ended = Cell::new(0);
        let work = AssertUnwindSafe(|| {
            let _end = AtEnd(|| ended.set(ended.get() + 1));
            panic!("in the middle");
        });
        assert!(catch_unwind(work).is_err());
        assert_eq!(ended.get(), 1);
    }
}
