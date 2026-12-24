//! ADR-0130 (with Amendment A): accepted-task notices to a project's channel. The owner names a channel per Review-enabled shared
//! project; when a report there is accepted, the hub keeps a notice (the task, the accepted revision and when, the channel; never the
//! dispatcher or the reviewer) in its settings store, in the acceptance's own transaction, and records a content-free hint
//! (`ProjectNoticesChanged`) so an entitled window reads the page again. Notices are rows, not events: the limits (50 per project
//! channel, 10,000 on the hub) and the 30-day expiry really remove them, and every page is read with today's access.

use agora_protocol::v1;
use prost::Message;
use sha2::{Digest, Sha256};

use crate::store::{EventStore, SqliteStore, StoreError};

const SETTINGS_PREFIX: &str = "project_notices.settings.";
const NOTICE_PREFIX: &str = "project_notices.notice.";
/// ADR-0130 Amendment B: a person's own notices (tasks they gave that were accepted), keyed by the start of the SHA-256 of their id.
const PERSONAL_PREFIX: &str = "personal_notices.notice.";
/// ADR-0169 Amendment B: a flow's messages to a person, keyed as their notices, and kept apart from them so neither pushes out the other.
const FLOW_PREFIX: &str = "personal_notices.flow.";
/// The most personal notices kept for one person, and apart from them, the most flow messages (ADR-0169 Amendment B decision 3).
pub const PER_RECIPIENT: usize = 50;
pub const FLOW_PER_RECIPIENT: usize = 50;
/// The longest flow message text kept, in bytes: a flow's TOML allows no longer one (`agora_core::flow::MAX_TEXT`).
pub const FLOW_TEXT_MAX: usize = agora_core::flow::MAX_TEXT;
/// The most notices kept for one project's channel, and on the hub, and how long one is kept.
pub const PER_CHANNEL: usize = 50;
pub const ON_HUB: usize = 10_000;
pub const KEEP_MS: u64 = 30 * 24 * 3_600_000;
/// The most notices one page gives.
pub const PAGE_MAX: u32 = 50;

/// A channel as a setting names it: `#` and 1 to 32 of `[a-z0-9_-]`.
pub fn valid_channel(channel: &str) -> bool {
    channel.strip_prefix('#').is_some_and(|n| {
        (1..=32).contains(&n.len())
            && n.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    })
}

fn settings_key(project: &str) -> String {
    format!("{SETTINGS_PREFIX}{project}")
}

/// A project's part of a notice key: the start of the SHA-256 of its id, so no project's keys are a prefix of another's (an id may hold
/// `/` or glob characters; review of e0300a93).
fn project_part(project: &str) -> String {
    Sha256::digest(project.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The settings key prefix of one project's notices (the store adds the `*`).
fn notices_glob(project: &str) -> String {
    format!("{NOTICE_PREFIX}{}.", project_part(project))
}

fn notice_key(project: &str, notice_id: &str) -> String {
    format!("{NOTICE_PREFIX}{}.{notice_id}", project_part(project))
}

/// The owner's settings for `project` (`dispatcher`, `channel`); defaults (off) when none were saved.
pub fn settings(
    store: &SqliteStore,
    project: &str,
) -> Result<v1::ProjectNoticesSettings, StoreError> {
    // ADR-0189: settings saved before the project's repository moved are read under its new id.
    let saved = crate::store::project_setting(store, SETTINGS_PREFIX, project)?
        .and_then(|b| v1::ProjectNoticesSettings::decode(b.as_slice()).ok())
        .unwrap_or_default();
    Ok(v1::ProjectNoticesSettings {
        project_id: project.to_string(),
        dispatcher: saved.dispatcher,
        channel: saved.channel,
        active: false,
        inactive_reason: String::new(),
    })
}

/// Saves the owner's settings for `project`. `Err(field)` for a channel that is not one (`#` and 1 to 32 of `[a-z0-9_-]`).
pub fn set_settings(
    store: &SqliteStore,
    set: &v1::ProjectNoticesSettingsSet,
    project: &str,
) -> Result<Result<(), &'static str>, StoreError> {
    if !set.channel.is_empty() && !valid_channel(&set.channel) {
        return Ok(Err("channel"));
    }
    let saved = v1::ProjectNoticesSettings {
        project_id: project.to_string(),
        dispatcher: set.dispatcher,
        channel: set.channel.clone(),
        active: false,
        inactive_reason: String::new(),
    };
    store.set_setting(&settings_key(project), &saved.encode_to_vec())?;
    Ok(Ok(()))
}

/// The stable id of the notice of `revision` of `task` in `project` to `channel`: a retry of the same acceptance never makes a second.
pub fn notice_id(project: &str, task: &str, revision: u64, channel: &str) -> String {
    let mut h = Sha256::new();
    for part in [
        project.as_bytes(),
        task.as_bytes(),
        &revision.to_be_bytes(),
        channel.as_bytes(),
    ] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The notice to keep with an acceptance (its settings key and bytes), when `project`'s channel notices are on.
pub fn pending(
    store: &SqliteStore,
    project: &str,
    task: &str,
    revision: u64,
    accepted_ms: u64,
) -> Result<Option<(String, Vec<u8>)>, StoreError> {
    let s = settings(store, project)?;
    if s.channel.is_empty() {
        return Ok(None);
    }
    let id = notice_id(project, task, revision, &s.channel);
    let notice = v1::ProjectNotice {
        notice_id: id.clone(),
        project_id: project.to_string(),
        task_id: task.to_string(),
        report_revision: revision,
        accepted_ms,
        channel: s.channel,
        created_ms: accepted_ms,
    };
    Ok(Some((notice_key(project, &id), notice.encode_to_vec())))
}

fn all_of(store: &SqliteStore, glob: &str) -> Result<Vec<v1::ProjectNotice>, StoreError> {
    Ok(store
        .settings_with_prefix(glob)?
        .iter()
        .filter_map(|b| v1::ProjectNotice::decode(b.as_slice()).ok())
        .collect())
}

/// `project`'s notices only (the key already separates them; the id is checked again). ADR-0189: with those kept under its former ids
/// (a repository that moved), given under its id; their own ids differ, so none is given twice.
fn of_project(store: &SqliteStore, project: &str) -> Result<Vec<v1::ProjectNotice>, StoreError> {
    let mut mine = Vec::new();
    for id in std::iter::once(project.to_string()).chain(agora_core::former_ids(project)) {
        mine.extend(
            all_of(store, &notices_glob(&id))?
                .into_iter()
                .filter(|n| n.project_id == id)
                .map(|n| v1::ProjectNotice {
                    project_id: project.to_string(),
                    ..n
                }),
        );
    }
    Ok(mine)
}

/// Removes what the limits and the expiry no longer keep: notices older than 30 days, then the oldest beyond 50 of `project`'s channel,
/// then the oldest beyond 10,000 on the hub. Never touches the board. Read and removed in one write transaction (audit F238).
/// `aged_ms`: the time now when the clock may be trusted for an age (`Hub::notices_aged_ms`); `None` and nothing goes for its age alone.
/// With it, a notice whose date is still to come is dated just past first ([`Kept::of`]).
pub fn prune(store: &SqliteStore, project: &str, aged_ms: Option<u64>) -> Result<(), StoreError> {
    let glob = notices_glob(project);
    store.prune_settings(&[NOTICE_PREFIX, PERSONAL_PREFIX, FLOW_PREFIX], |rows| {
        let (kept, dated) = Kept::of(rows, aged_ms);
        let mine: Vec<&Kept> = kept
            .iter()
            .filter(|n| n.key.starts_with(&glob) && n.project.as_deref() == Some(project))
            .collect();
        (dated, gone(&kept, mine, PER_CHANNEL, aged_ms))
    })?;
    Ok(())
}

/// A notice as the limits see it: its key, when it was made, its id, and its project (a channel notice; `None` for a personal one or a
/// flow message).
struct Kept {
    key: String,
    created_ms: u64,
    notice_id: String,
    project: Option<String>,
}

impl Kept {
    /// The channel and personal notices and flow messages among `rows` (one that cannot be read is left alone), and the rows of those
    /// that get another date. t-15157: a notice made while the hub's clock read ahead has a date still to come, so it stood after every
    /// later one until that day; with a clock that may be trusted (`now_ms`) it is dated just past, in the order these had.
    fn of(
        rows: Vec<(String, Vec<u8>)>,
        now_ms: Option<u64>,
    ) -> (Vec<Kept>, Vec<(String, Vec<u8>)>) {
        let mut read: Vec<(String, Row)> = rows
            .into_iter()
            .filter_map(|(key, bytes)| Row::read(&key, &bytes).map(|row| (key, row)))
            .collect();
        let mut dated = Vec::new();
        if let Some(now) = now_ms {
            let mut ahead: Vec<&mut (String, Row)> = read
                .iter_mut()
                .filter(|(_, row)| row.created_ms() > now)
                .collect();
            ahead.sort_by_key(|(_, row)| std::cmp::Reverse(row.created_ms()));
            for (before, (key, row)) in (1u64..).zip(ahead) {
                row.set_created_ms(now.saturating_sub(before));
                dated.push((key.clone(), row.bytes()));
            }
        }
        let kept = read.into_iter().map(|(key, row)| row.kept(key)).collect();
        (kept, dated)
    }
}

/// One kept row of the three kinds.
enum Row {
    Channel(v1::ProjectNotice),
    Personal(v1::PersonalNotice),
    Flow(v1::FlowPersonNotice),
}

impl Row {
    fn read(key: &str, bytes: &[u8]) -> Option<Row> {
        if key.starts_with(FLOW_PREFIX) {
            v1::FlowPersonNotice::decode(bytes).ok().map(Row::Flow)
        } else if key.starts_with(NOTICE_PREFIX) {
            v1::ProjectNotice::decode(bytes).ok().map(Row::Channel)
        } else {
            v1::PersonalNotice::decode(bytes).ok().map(Row::Personal)
        }
    }

    fn created_ms(&self) -> u64 {
        match self {
            Row::Channel(n) => n.created_ms,
            Row::Personal(n) => n.created_ms,
            Row::Flow(n) => n.created_ms,
        }
    }

    fn set_created_ms(&mut self, at_ms: u64) {
        match self {
            Row::Channel(n) => n.created_ms = at_ms,
            Row::Personal(n) => n.created_ms = at_ms,
            Row::Flow(n) => n.created_ms = at_ms,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        match self {
            Row::Channel(n) => n.encode_to_vec(),
            Row::Personal(n) => n.encode_to_vec(),
            Row::Flow(n) => n.encode_to_vec(),
        }
    }

    fn kept(self, key: String) -> Kept {
        let created_ms = self.created_ms();
        let (notice_id, project) = match self {
            Row::Channel(n) => (n.notice_id, Some(n.project_id)),
            Row::Personal(n) => (n.notice_id, None),
            Row::Flow(n) => (n.notice_id, None),
        };
        Kept {
            key,
            created_ms,
            notice_id,
            project,
        }
    }
}

/// The keys to remove: of `own` (one channel's or one person's notices among `all`), those older than 30 days and the oldest beyond
/// `most` (`aged_ms` as for [`prune`]); then, of everything left, the oldest beyond the hub-wide 10,000 (decision 4).
fn gone(all: &[Kept], mut own: Vec<&Kept>, most: usize, aged_ms: Option<u64>) -> Vec<String> {
    own.sort_by(|a, b| (b.created_ms, &b.notice_id).cmp(&(a.created_ms, &a.notice_id)));
    let mut gone: std::collections::BTreeSet<&str> = own
        .iter()
        .enumerate()
        .filter(|(i, n)| {
            *i >= most || aged_ms.is_some_and(|now| now.saturating_sub(n.created_ms) > KEEP_MS)
        })
        .map(|(_, n)| n.key.as_str())
        .collect();
    let mut left: Vec<(u64, &str, &str)> = all
        .iter()
        .filter(|n| !gone.contains(n.key.as_str()))
        .map(|n| (n.created_ms, n.notice_id.as_str(), n.key.as_str()))
        .collect();
    if left.len() > ON_HUB {
        left.sort();
        let over = left.len() - ON_HUB;
        gone.extend(left[..over].iter().map(|(_, _, key)| *key));
    }
    gone.into_iter().map(str::to_string).collect()
}

fn personal_glob(user: &str) -> String {
    format!("{PERSONAL_PREFIX}{}.", project_part(user))
}

fn flow_glob(user: &str) -> String {
    format!("{FLOW_PREFIX}{}.", project_part(user))
}

/// ADR-0169 Amendment B decision 3: a flow message's id, stable over the board's writer (empty for the hub's own), the project, the
/// flow's version, the task, the step and the writer's time of it, so an event replayed after a reconnect adds nothing.
pub fn flow_message_id(
    writer: &str,
    project: &str,
    flow_sha256: &[u8],
    task: &str,
    step: &str,
    at_ms: u64,
) -> String {
    let mut h = Sha256::new();
    for part in [
        b"flow-message".as_slice(),
        writer.as_bytes(),
        project.as_bytes(),
        flow_sha256,
        task.as_bytes(),
        step.as_bytes(),
        &at_ms.to_be_bytes(),
    ] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A flow's message to one person, as [`flow_message_row`] keeps it.
pub struct FlowMessage<'a> {
    /// The board's writer: a machine's own board, or empty for the hub's shared board.
    pub writer: &'a str,
    pub project: &'a str,
    pub flow_sha256: &'a [u8],
    pub flow_name: &'a str,
    pub task: &'a str,
    pub step: &'a str,
    /// The step's text, from the statement the person signed.
    pub text: &'a str,
    /// The writer's time of the step (part of the id only).
    pub at_ms: u64,
}

/// ADR-0169 Amendment B: the row (settings key and bytes) of a flow's message `m` to `user`, made at the hub's `now_ms`. The text is cut
/// to [`FLOW_TEXT_MAX`] bytes on a character boundary.
pub fn flow_message_row(user: &str, m: &FlowMessage<'_>, now_ms: u64) -> (String, Vec<u8>) {
    let id = flow_message_id(m.writer, m.project, m.flow_sha256, m.task, m.step, m.at_ms);
    let mut end = m.text.len().min(FLOW_TEXT_MAX);
    while !m.text.is_char_boundary(end) {
        end -= 1;
    }
    let notice = v1::FlowPersonNotice {
        notice_id: id.clone(),
        project_id: m.project.to_string(),
        task_id: m.task.to_string(),
        flow_name: m.flow_name.to_string(),
        text: m.text[..end].to_string(),
        created_ms: now_ms,
    };
    (format!("{}{id}", flow_glob(user)), notice.encode_to_vec())
}

fn flow_messages_of(
    store: &SqliteStore,
    user: &str,
) -> Result<Vec<v1::FlowPersonNotice>, StoreError> {
    Ok(store
        .settings_with_prefix_keyed(&flow_glob(user))?
        .into_iter()
        .filter_map(|(_, b)| v1::FlowPersonNotice::decode(b.as_slice()).ok())
        .collect())
}

/// ADR-0130 Amendment B: the personal notice to keep with an acceptance for `user`, who gave the task, or whose leader did (`by_leader`,
/// t-6239) (its settings key and bytes). Its id is stable per project, task, revision and recipient, so an identical retry never makes a
/// second.
pub fn personal_pending(
    project: &str,
    task: &str,
    revision: u64,
    accepted_ms: u64,
    user: &str,
    by_leader: bool,
) -> (String, Vec<u8>) {
    let id = notice_id(project, task, revision, &format!("@{user}"));
    let notice = v1::PersonalNotice {
        notice_id: id.clone(),
        project_id: project.to_string(),
        task_id: task.to_string(),
        report_revision: revision,
        accepted_ms,
        created_ms: accepted_ms,
        by_leader,
    };
    (
        format!("{}{id}", personal_glob(user)),
        notice.encode_to_vec(),
    )
}

fn personal_of(
    store: &SqliteStore,
    user: &str,
) -> Result<Vec<(String, v1::PersonalNotice)>, StoreError> {
    Ok(store
        .settings_with_prefix_keyed(&personal_glob(user))?
        .into_iter()
        .filter_map(|(k, b)| {
            v1::PersonalNotice::decode(b.as_slice())
                .ok()
                .map(|n| (k, n))
        })
        .collect())
}

/// Removes `user`'s notices older than 30 days and the oldest beyond 50, then applies the hub-wide limit. Never touches the board. Read
/// and removed in one write transaction (audit F238).
pub fn personal_prune(
    store: &SqliteStore,
    user: &str,
    aged_ms: Option<u64>,
) -> Result<(), StoreError> {
    let glob = personal_glob(user);
    store.prune_settings(&[NOTICE_PREFIX, PERSONAL_PREFIX, FLOW_PREFIX], |rows| {
        let (kept, dated) = Kept::of(rows, aged_ms);
        let mine: Vec<&Kept> = kept
            .iter()
            .filter(|n| n.project.is_none() && n.key.starts_with(&glob))
            .collect();
        (dated, gone(&kept, mine, PER_RECIPIENT, aged_ms))
    })?;
    Ok(())
}

/// ADR-0169 Amendment B decision 3: removes `user`'s flow messages older than 30 days and the oldest beyond 50 (their accepted-task
/// notices are counted apart), then applies the hub-wide limit. Read and removed in one write transaction.
pub fn flow_messages_prune(
    store: &SqliteStore,
    user: &str,
    aged_ms: Option<u64>,
) -> Result<(), StoreError> {
    let glob = flow_glob(user);
    store.prune_settings(&[NOTICE_PREFIX, PERSONAL_PREFIX, FLOW_PREFIX], |rows| {
        let (kept, dated) = Kept::of(rows, aged_ms);
        let mine: Vec<&Kept> = kept.iter().filter(|n| n.key.starts_with(&glob)).collect();
        (dated, gone(&kept, mine, FLOW_PER_RECIPIENT, aged_ms))
    })?;
    Ok(())
}

/// One page of `user`'s own notices and flow messages (ADR-0169 Amendment B decision 2), oldest first after the cursor, which runs over
/// both lists in one order, at most `limit` (1 to 50) of both together, and whether more follow; a notice of a project `can_read`
/// refuses now, and an expired one, is not given.
pub fn personal_page(
    store: &SqliteStore,
    user: &str,
    req: &v1::PersonalNoticesPage,
    now_ms: u64,
    can_read: impl Fn(&str) -> bool,
) -> Result<v1::PersonalNoticesPageResult, StoreError> {
    enum One {
        Accepted(v1::PersonalNotice),
        Flow(v1::FlowPersonNotice),
    }
    impl One {
        fn order(&self) -> (u64, &str) {
            match self {
                One::Accepted(n) => (n.created_ms, n.notice_id.as_str()),
                One::Flow(n) => (n.created_ms, n.notice_id.as_str()),
            }
        }
    }
    let limit = req.limit.clamp(1, PAGE_MAX) as usize;
    let shown = |created_ms: u64, notice_id: &str, project: &str| {
        now_ms.saturating_sub(created_ms) <= KEEP_MS
            && can_read(project)
            && (created_ms, notice_id) > (req.after_created_ms, req.after_notice_id.as_str())
    };
    let mut mine: Vec<One> = personal_of(store, user)?
        .into_iter()
        .map(|(_, n)| n)
        .filter(|n| shown(n.created_ms, &n.notice_id, &n.project_id))
        .map(One::Accepted)
        .chain(
            flow_messages_of(store, user)?
                .into_iter()
                .filter(|n| shown(n.created_ms, &n.notice_id, &n.project_id))
                .map(One::Flow),
        )
        .collect();
    mine.sort_by(|a, b| a.order().cmp(&b.order()));
    let more = mine.len() > limit;
    mine.truncate(limit);
    let mut page = v1::PersonalNoticesPageResult {
        notices: Vec::new(),
        more,
        flow_messages: Vec::new(),
    };
    for one in mine {
        match one {
            One::Accepted(n) => page.notices.push(n),
            One::Flow(n) => page.flow_messages.push(n),
        }
    }
    Ok(page)
}

/// ADR-0130 Amendment C (t-6547): one page of `project`'s notices for an agent: those made at `since_ms` or later, oldest first, after the
/// notice `after` (from the oldest when it is not among them: unknown, or expired), at most `limit`, and whether more follow.
pub fn agent_page(
    store: &SqliteStore,
    project: &str,
    after: Option<&str>,
    limit: usize,
    since_ms: u64,
) -> Result<(Vec<v1::ProjectNotice>, bool), StoreError> {
    let mut mine: Vec<v1::ProjectNotice> = of_project(store, project)?
        .into_iter()
        .filter(|n| n.created_ms >= since_ms)
        .collect();
    mine.sort_by(|a, b| (a.created_ms, &a.notice_id).cmp(&(b.created_ms, &b.notice_id)));
    let start = after
        .and_then(|a| mine.iter().position(|n| n.notice_id == a))
        .map_or(0, |i| i + 1);
    let mut page = mine.split_off(start);
    let more = page.len() > limit;
    page.truncate(limit);
    Ok((page, more))
}

/// One page of `project`'s notices, oldest first after the cursor, at most `limit` (1 to 50), and whether more follow. Expired notices
/// are not given.
pub fn page(
    store: &SqliteStore,
    project: &str,
    req: &v1::ProjectNoticesPage,
    now_ms: u64,
) -> Result<v1::ProjectNoticesPageResult, StoreError> {
    let limit = req.limit.clamp(1, PAGE_MAX) as usize;
    let mut mine: Vec<v1::ProjectNotice> = of_project(store, project)?
        .into_iter()
        .filter(|n| now_ms.saturating_sub(n.created_ms) <= KEEP_MS)
        .filter(|n| {
            (n.created_ms, n.notice_id.as_str())
                > (req.after_created_ms, req.after_notice_id.as_str())
        })
        .collect();
    mine.sort_by(|a, b| (a.created_ms, &a.notice_id).cmp(&(b.created_ms, &b.notice_id)));
    let more = mine.len() > limit;
    mine.truncate(limit);
    Ok(v1::ProjectNoticesPageResult {
        notices: mine,
        more,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Audit F238: the limits pick from one reading, a channel's (or a person's) own first, then the hub-wide one over channel and
    /// personal notices together, oldest first.
    #[test]
    fn the_limits_take_a_channels_expired_and_extra_then_the_hubs_oldest() {
        let kept = |key: String, created_ms: u64, project: Option<&str>| Kept {
            notice_id: key.clone(),
            key,
            created_ms,
            project: project.map(str::to_string),
        };
        let now = KEEP_MS + 1_000_000;
        let mut all: Vec<Kept> = (0..ON_HUB as u64)
            .map(|i| kept(format!("personal.{i:05}"), now - 900_000 + i, None))
            .collect();
        all.push(kept("channel.old".into(), 1, Some("p")));
        for i in 0..(PER_CHANNEL as u64 + 2) {
            all.push(kept(
                format!("channel.{i:03}"),
                now - 500_000 + i,
                Some("p"),
            ));
        }
        let own: Vec<&Kept> = all.iter().filter(|n| n.project.is_some()).collect();
        let mut out = gone(&all, own, PER_CHANNEL, Some(now));
        out.sort();
        // The channel: the expired one and its two oldest beyond 50. Then the hub: 10,000 + 50 left, so its 50 oldest (personal) go.
        assert!(out.contains(&"channel.old".to_string()));
        assert!(
            out.contains(&"channel.000".to_string()) && out.contains(&"channel.001".to_string())
        );
        assert!(!out.contains(&"channel.002".to_string()));
        let personal: Vec<&String> = out.iter().filter(|k| k.starts_with("personal.")).collect();
        assert_eq!(personal.len(), PER_CHANNEL);
        assert_eq!(personal[0], "personal.00000");
        assert_eq!(out.len(), 3 + PER_CHANNEL);
    }

    fn store(name: &str) -> (SqliteStore, std::path::PathBuf) {
        let path =
            std::env::temp_dir().join(format!("agora-notices-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        (SqliteStore::open(&path).unwrap(), path)
    }

    #[test]
    fn a_project_never_sees_another_whose_id_starts_with_its_own() {
        let (s, path) = store("prefix");
        for project in ["a", "a/b"] {
            set_settings(
                &s,
                &v1::ProjectNoticesSettingsSet {
                    project_id: project.into(),
                    dispatcher: false,
                    channel: "#dev".into(),
                },
                project,
            )
            .unwrap()
            .unwrap();
            let (k, v) = pending(&s, project, "t", 1, 10).unwrap().unwrap();
            s.set_setting(&k, &v).unwrap();
        }
        let read = |p: &str| {
            page(
                &s,
                p,
                &v1::ProjectNoticesPage {
                    limit: 50,
                    ..Default::default()
                },
                20,
            )
            .unwrap()
            .notices
        };
        assert_eq!(
            read("a")
                .iter()
                .map(|n| n.project_id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        prune(&s, "a", Some(10 + KEEP_MS + 1)).unwrap();
        assert!(read("a").is_empty());
        assert_eq!(read("a/b").len(), 1, "pruning a never touches a/b");
        drop(s);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0189: the owner's settings and the notices kept before the project's repository moved are the project's under its new id;
    /// nothing is rewritten.
    #[test]
    fn settings_and_notices_kept_under_a_moved_projects_old_id_are_read_under_its_new_one() {
        let s = SqliteStore::open_in_memory().unwrap();
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        set_settings(
            &s,
            &v1::ProjectNoticesSettingsSet {
                project_id: old.clone(),
                dispatcher: true,
                channel: "#dev".into(),
            },
            &old,
        )
        .unwrap()
        .unwrap();
        let read = settings(&s, &new).unwrap();
        assert_eq!(
            (
                read.project_id.as_str(),
                read.dispatcher,
                read.channel.as_str()
            ),
            (new.as_str(), true, "#dev")
        );
        let (k, v) = pending(&s, &old, "t1", 1, 1000).unwrap().unwrap();
        s.set_setting(&k, &v).unwrap();
        let (k, v) = pending(&s, &new, "t2", 1, 1001).unwrap().unwrap();
        s.set_setting(&k, &v).unwrap();
        let req = v1::ProjectNoticesPage {
            limit: 50,
            ..Default::default()
        };
        let notices = page(&s, &new, &req, 2000).unwrap().notices;
        assert_eq!(
            notices
                .iter()
                .map(|n| (n.task_id.as_str(), n.project_id.as_str()))
                .collect::<Vec<_>>(),
            [("t1", new.as_str()), ("t2", new.as_str())]
        );
        assert_eq!(agent_page(&s, &new, None, 50, 0).unwrap().0, notices);
        assert!(
            s.setting(&settings_key(&new)).unwrap().is_none(),
            "read, not rewritten"
        );
        // A2: once the new id has its own settings, they win; the old record is never merged in.
        set_settings(
            &s,
            &v1::ProjectNoticesSettingsSet {
                project_id: new.clone(),
                dispatcher: false,
                channel: String::new(),
            },
            &new,
        )
        .unwrap()
        .unwrap();
        let read = settings(&s, &new).unwrap();
        assert!(!read.dispatcher && read.channel.is_empty());
    }

    #[test]
    fn a_channel_is_a_short_plain_name() {
        for ok in ["#dev", "#a", "#review_2-x", &format!("#{}", "a".repeat(32))] {
            assert!(valid_channel(ok), "{ok}");
        }
        for bad in [
            "dev",
            "#",
            "#Dev",
            "#dev ops",
            "#é",
            &format!("#{}", "a".repeat(33)),
        ] {
            assert!(!valid_channel(bad), "{bad}");
        }
    }

    #[test]
    fn notices_are_kept_once_bounded_paged_and_expired() {
        let (s, path) = store("keep");
        assert!(
            pending(&s, "p", "t1", 1, 10).unwrap().is_none(),
            "off by default"
        );
        let set = |channel: &str| v1::ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: false,
            channel: channel.into(),
        };
        assert_eq!(set_settings(&s, &set("dev"), "p").unwrap(), Err("channel"));
        set_settings(&s, &set("#dev"), "p").unwrap().unwrap();
        assert_eq!(settings(&s, "p").unwrap().channel, "#dev");
        // The same acceptance gives the same id.
        let (k1, _) = pending(&s, "p", "t1", 1, 10).unwrap().unwrap();
        assert_eq!(pending(&s, "p", "t1", 1, 99).unwrap().unwrap().0, k1);
        for i in 0..55u64 {
            let (k, v) = pending(&s, "p", &format!("t{i}"), 1, 1000 + i)
                .unwrap()
                .unwrap();
            s.set_setting(&k, &v).unwrap();
        }
        set_settings(
            &s,
            &v1::ProjectNoticesSettingsSet {
                project_id: "q".into(),
                dispatcher: false,
                channel: "#ops".into(),
            },
            "q",
        )
        .unwrap()
        .unwrap();
        let (k, v) = pending(&s, "q", "x", 1, 1000).unwrap().unwrap();
        s.set_setting(&k, &v).unwrap();
        prune(&s, "p", Some(2000)).unwrap();
        let first = page(
            &s,
            "p",
            &v1::ProjectNoticesPage {
                project_id: "p".into(),
                limit: 20,
                ..Default::default()
            },
            2000,
        )
        .unwrap();
        assert_eq!(first.notices.len(), 20);
        assert!(first.more);
        assert_eq!(
            first.notices[0].task_id, "t5",
            "the five oldest went beyond 50"
        );
        let last = first.notices.last().unwrap();
        let rest = page(
            &s,
            "p",
            &v1::ProjectNoticesPage {
                project_id: "p".into(),
                after_created_ms: last.created_ms,
                after_notice_id: last.notice_id.clone(),
                limit: 50,
            },
            2000,
        )
        .unwrap();
        assert_eq!((rest.notices.len(), rest.more), (30, false));
        // Another project's notices are its own; a month later every notice of `p` is gone.
        assert_eq!(
            page(
                &s,
                "q",
                &v1::ProjectNoticesPage {
                    limit: 50,
                    ..Default::default()
                },
                2000
            )
            .unwrap()
            .notices
            .len(),
            1
        );
        prune(&s, "p", Some(2000 + KEEP_MS + 2000)).unwrap();
        assert!(page(
            &s,
            "p",
            &v1::ProjectNoticesPage {
                limit: 50,
                ..Default::default()
            },
            2000
        )
        .unwrap()
        .notices
        .is_empty());
        drop(s);
        let _ = std::fs::remove_file(&path);
    }

    /// t-15157: a notice made while the hub's clock read ahead has a date still to come. Once the clock is trusted, the next clean-up
    /// gives it one just past: an agent that read it as its last gets what came after it, and right notices do not go before it.
    #[test]
    fn a_notice_with_a_date_still_to_come_gets_one_just_past() {
        let (s, path) = store("ahead");
        set_settings(
            &s,
            &v1::ProjectNoticesSettingsSet {
                project_id: "p".into(),
                dispatcher: false,
                channel: "#dev".into(),
            },
            "p",
        )
        .unwrap()
        .unwrap();
        let put = |task: &str, made: u64| {
            let (k, v) = pending(&s, "p", task, 1, made).unwrap().unwrap();
            s.set_setting(&k, &v).unwrap();
        };
        let now = 40 * KEEP_MS;
        let tasks = |after: Option<&str>| -> Vec<String> {
            let after = after.map(|t| notice_id("p", t, 1, "#dev"));
            let (page, _) = agent_page(&s, "p", after.as_deref(), 100, 0).unwrap();
            page.into_iter().map(|n| n.task_id).collect()
        };
        put("before", now - 10);
        put("ahead-1", now + KEEP_MS);
        put("ahead-2", now + 2 * KEEP_MS);
        put("next", now);
        // A clock that is not trusted changes no date.
        prune(&s, "p", None).unwrap();
        assert_eq!(tasks(None), ["before", "next", "ahead-1", "ahead-2"]);
        prune(&s, "p", Some(now)).unwrap();
        assert_eq!(tasks(None), ["before", "ahead-1", "ahead-2", "next"]);
        assert_eq!(tasks(Some("ahead-2")), ["next"]);
        for i in 0..49u64 {
            put(&format!("later-{i}"), now + 100 + i);
        }
        prune(&s, "p", Some(now + 200)).unwrap();
        let left = tasks(None);
        assert_eq!((left.len(), left[0].as_str()), (50, "next"));
        drop(s);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0169 Amendment B decisions 2 and 3 (t-6526): a person's flow messages and accepted-task notices are paged as one list in one
    /// order, `limit` counting both, each list capped at 50 apart so neither pushes out the other; a flow message's id is stable over
    /// what it says, its text is cut to the flow's own limit, and a project the person cannot read now is left out.
    #[test]
    fn flow_messages_and_notices_page_together_and_are_capped_apart() {
        let (s, path) = store("flow-messages");
        let msg = |task: &'static str, text: &'static str, at_ms: u64| FlowMessage {
            writer: "n1",
            project: "p",
            flow_sha256: &[7; 32],
            flow_name: "lead-dev",
            task,
            step: "tell",
            text,
            at_ms,
        };
        // Stable over what it names; any of it changed, another id.
        let one = flow_message_row("u", &msg("t-1", "x", 5), 10);
        assert_eq!(one.0, flow_message_row("u", &msg("t-1", "y", 5), 99).0);
        assert_ne!(one.0, flow_message_row("u", &msg("t-1", "x", 6), 10).0);
        assert_ne!(one.0, flow_message_row("u", &msg("t-2", "x", 5), 10).0);
        assert_ne!(one.0, flow_message_row("v", &msg("t-1", "x", 5), 10).0);
        let mut other = msg("t-1", "x", 5);
        other.writer = "";
        assert_ne!(one.0, flow_message_row("u", &other, 10).0);
        // The text is cut on a character boundary.
        let long: &'static str = Box::leak("é".repeat(FLOW_TEXT_MAX).into_boxed_str());
        let cut = v1::FlowPersonNotice::decode(
            flow_message_row("u", &msg("t-9", long, 1), 1).1.as_slice(),
        )
        .unwrap();
        assert_eq!(cut.text.len(), FLOW_TEXT_MAX);
        // Interleaved by time: an accepted-task notice at 20, flow messages at 10 and 30.
        let now = 1_000;
        for (task, at) in [("t-1", 10), ("t-3", 30)] {
            let (k, v) = flow_message_row("u", &msg(task, "look", at), at);
            s.set_setting(&k, &v).unwrap();
        }
        let (k, v) = personal_pending("p", "t-2", 1, 20, "u", false);
        s.set_setting(&k, &v).unwrap();
        let req = |limit: u32, after: (u64, &str)| v1::PersonalNoticesPage {
            limit,
            after_created_ms: after.0,
            after_notice_id: after.1.to_string(),
        };
        let all = personal_page(&s, "u", &req(50, (0, "")), now, |_| true).unwrap();
        assert_eq!(
            (all.flow_messages.len(), all.notices.len(), all.more),
            (2, 1, false)
        );
        let first = personal_page(&s, "u", &req(2, (0, "")), now, |_| true).unwrap();
        assert_eq!(
            (
                first
                    .flow_messages
                    .iter()
                    .map(|m| m.task_id.as_str())
                    .collect::<Vec<_>>(),
                first
                    .notices
                    .iter()
                    .map(|n| n.task_id.as_str())
                    .collect::<Vec<_>>(),
                first.more
            ),
            (vec!["t-1"], vec!["t-2"], true)
        );
        let last = &first.notices[0];
        let rest = personal_page(
            &s,
            "u",
            &req(2, (last.created_ms, &last.notice_id)),
            now,
            |_| true,
        )
        .unwrap();
        assert_eq!(
            (
                rest.flow_messages.len(),
                rest.flow_messages[0].task_id.as_str(),
                rest.notices.len(),
                rest.more
            ),
            (1, "t-3", 0, false)
        );
        // A project the person cannot read now: neither list.
        let none = personal_page(&s, "u", &req(50, (0, "")), now, |p| p != "p").unwrap();
        assert!(none.flow_messages.is_empty() && none.notices.is_empty());
        // 60 flow messages: the newest 50 are kept, and the accepted-task notice too.
        for i in 0..60u64 {
            let task: &'static str = Box::leak(format!("t-{}", 100 + i).into_boxed_str());
            let (k, v) = flow_message_row("u", &msg(task, "look", 100 + i), 100 + i);
            s.set_setting(&k, &v).unwrap();
        }
        flow_messages_prune(&s, "u", Some(200)).unwrap();
        personal_prune(&s, "u", Some(200)).unwrap();
        let kept = flow_messages_of(&s, "u").unwrap();
        assert_eq!(kept.len(), FLOW_PER_RECIPIENT);
        assert!(
            kept.iter().all(|m| m.created_ms >= 110),
            "the oldest went first"
        );
        assert_eq!(personal_of(&s, "u").unwrap().len(), 1, "counted apart");
        // Older than 30 days: gone.
        flow_messages_prune(&s, "u", Some(160 + KEEP_MS)).unwrap();
        assert_eq!(flow_messages_of(&s, "u").unwrap().len(), 0);
        drop(s);
        let _ = std::fs::remove_file(&path);
    }
}
