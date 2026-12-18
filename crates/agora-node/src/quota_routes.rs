//! Plan limits on owner routes (ADR-0156 slice 1, decision 5 and implementation notes 8 and 9): what the machine sends a project view
//! of one plan-limit reading. The reading is resolved to its route **when it is observed**, from the run it came from and the account
//! that run was launched with (or the default login), against the owner's signed quota groups (`quota_groups`); what waits here is
//! already a route, so nothing is resolved again when it is sent. Only the route's name leaves the machine: never the account, the run
//! or the default login's identity. Pure: time and the group lookup are given, nothing here reads a file or writes an event.
//!
//! ADR-0091's `AgentQuotaObserved` and its gate (`usage_quota`) are untouched; this is a second, additive view of the same readings.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use agora_adapters::usage::{QuotaRaw, QuotaSample};
use agora_protocol::v1::QuotaRouteObserved;

pub use crate::usage_quota::{MIN_GAP, SOURCE_FILE, SOURCE_STATUS_LINE};

/// `attribution`: a status-line report from a run the machine launched, mapped by the account it was launched with.
pub const ATTRIBUTION_RUN: &str = "run";
/// `attribution`: a file reading the machine can show belongs to its default login.
pub const ATTRIBUTION_DEFAULT_LOGIN: &str = "default_login";
/// `attribution`: no rule ties the reading to one account (coupling unknown; never ready).
pub const ATTRIBUTION_MIXED: &str = "mixed";

/// Most routes and windows followed at once: a run cannot make the table grow without bound by inventing windows. A new one past the
/// limit replaces the one offered longest ago.
const MAX_ENTRIES: usize = 256;

/// The owner's group in force for `(kind, account)` (empty account: the default login) and when it was signed
/// (`quota_groups::QuotaGroups::group_of`).
pub type GroupOf<'a> = &'a dyn Fn(&str, &str) -> Option<(String, u64)>;

/// Where a reading came from, as the machine knows it when it reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A status-line report on the socket of one run. `account`: the account the machine launched that run with (`Some("")` the default
    /// login, `Some(id)` a named account of ADR-0134), or `None` when this machine did not launch it (it cannot say which account).
    Run { account: Option<String> },
    /// The tool's own usage file in the machine's home. `named_accounts`: the machine has a named account of that kind (then the file
    /// may hold any of them: `mixed`).
    File { named_accounts: bool },
}

/// The level of a used percent (ADR-0156 decision 4, the window's thresholds): `exhausted` only for a reading of 100 %.
pub fn level(used_percent: u32) -> &'static str {
    match used_percent {
        100.. => "exhausted",
        95.. => "critical",
        80.. => "low",
        _ => "ok",
    }
}

/// The route and attribution of a reading of `kind` observed at `observed_ms`, from its origin and the owner's group lookup
/// (`group_of(kind, account)`: the group in force and when the owner signed it). `login_since`: what the node knows of the identity of
/// the kind's default login (`login_identity`): `None` when it knows none (every reading of the default login is then `mixed`), else
/// when the identity in force was first seen (`0`: the first this node saw, never changed).
///
/// - A run launched with a named account counts for that account's group; with no group it is `mixed` (note 8: never the default
///   login's route).
/// - With an identity, a run on the default login counts for the default login's group, else the machine's own entry (route empty), and
///   a file reading counts for the default login only when the machine has no named account of that kind; otherwise `mixed`. Without
///   one, both are `mixed`.
/// - A login that changed (`login_since` above 0) is another login (note 9): a reading taken before the change, or with no group signed
///   since it, is `mixed` until the owner confirms the default login's route again, and a group signed before it is not applied.
/// - A run the machine did not launch is `mixed`.
/// - A group signed after the reading was observed does not apply to it (Q3: a mapping covers readings from its signature on).
///
/// The route is empty for the machine's own entry and always for `mixed`.
pub fn resolve(
    kind: &str,
    origin: &Origin,
    observed_ms: u64,
    login_since: Option<u64>,
    group_of: GroupOf,
) -> (String, &'static str) {
    let group = |account: &str| {
        group_of(kind, account).filter(|(_, signed_at_ms)| observed_ms >= *signed_at_ms)
    };
    let on_default_login = |attribution: &'static str| {
        let mixed = (String::new(), ATTRIBUTION_MIXED);
        let Some(since) = login_since else {
            return mixed;
        };
        if observed_ms < since {
            return mixed;
        }
        match group("") {
            Some((g, signed_at_ms)) if signed_at_ms >= since => (g, attribution),
            Some(_) => mixed,
            None if since > 0 => mixed,
            None => (String::new(), attribution),
        }
    };
    let named = |account: &str| group(account).map(|(g, _)| g);
    match origin {
        Origin::Run { account: None } => (String::new(), ATTRIBUTION_MIXED),
        Origin::Run { account: Some(a) } if a.is_empty() => on_default_login(ATTRIBUTION_RUN),
        Origin::Run { account: Some(a) } => match named(a) {
            Some(g) => (g, ATTRIBUTION_RUN),
            None => (String::new(), ATTRIBUTION_MIXED),
        },
        Origin::File {
            named_accounts: false,
        } => on_default_login(ATTRIBUTION_DEFAULT_LOGIN),
        Origin::File {
            named_accounts: true,
        } => (String::new(), ATTRIBUTION_MIXED),
    }
}

/// Whether the hub this node is connected to now agreed on `usage.quota_routes.v1` in its Welcome (agent-113's review of step 1: a row
/// goes out only to such a hub; a hub without it would refuse the event and stall the link). `0`: no agreeing hub now; otherwise a
/// number that changes at each agreeing Welcome, so the node tells a newly agreeing hub its last rows once ([`RouteGate::again`]).
/// ADR-0173 (t-5974) keeps a second one for `workspace.held_notice.v1` (`crate::held_watch`).
#[derive(Debug, Default)]
pub struct HubAgreement {
    next: AtomicU64,
    current: AtomicU64,
}

impl HubAgreement {
    /// The hub's Welcome: `agreed` when its capabilities list `usage.quota_routes.v1`. Returns the word it stored (0 when not agreed).
    pub fn welcomed(&self, agreed: bool) -> u64 {
        let now = if agreed {
            self.next
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
                .max(1)
        } else {
            0
        };
        self.current.store(now, Ordering::Release);
        now
    }

    /// The connection ended: nothing goes out until the next agreeing Welcome.
    pub fn ended(&self) {
        self.current.store(0, Ordering::Release);
    }

    pub fn current(&self) -> u64 {
        self.current.load(Ordering::Acquire)
    }
}

/// One connection's word: made from the hub's Welcome ([`HubAgreement::welcome`]), it ends that agreement when the connection ends
/// (dropped with it), and only that one: a later Welcome's agreement is left as it is.
#[derive(Debug)]
#[must_use = "the agreement ends when this is dropped"]
pub struct Welcomed {
    agreement: std::sync::Arc<HubAgreement>,
    generation: u64,
}

impl HubAgreement {
    /// [`Self::welcomed`] for one connection, ended when the returned value is dropped.
    pub fn welcome(self: &std::sync::Arc<Self>, agreed: bool) -> Welcomed {
        // The word this Welcome stored, not a second read of `current` (agora-ac's review: exact by construction).
        let generation = self.welcomed(agreed);
        Welcomed {
            agreement: std::sync::Arc::clone(self),
            generation,
        }
    }
}

impl Drop for Welcomed {
    fn drop(&mut self) {
        let _ = self.agreement.current.compare_exchange(
            self.generation,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

/// `(route, attribution, kind, window)`: one row of a project view. Two accounts of one kind on one machine are two keys, so one never
/// overwrites the other.
type Key = (String, &'static str, String, String);

struct Entry {
    /// What was sent last: `(level, resets_at_ms)`, and when, with the event itself (for [`RouteGate::again`]).
    sent: Option<((&'static str, u64), Instant, QuotaRouteObserved)>,
    /// The newest resolved reading that differs from what was sent and waits for its time.
    waiting: Option<QuotaRouteObserved>,
    /// The newest observation time seen for this row: an older one is dropped.
    newest_ms: u64,
    touched: Instant,
}

/// Pacing of route rows, as `usage_quota::QuotaGate` paces `AgentQuotaObserved`: per row at most one every [`MIN_GAP`], and only when
/// the level or the reset time changed (the percent is never sent in slice 1, so a percent that moves within a level says nothing).
#[derive(Default)]
pub struct RouteGate {
    rows: HashMap<Key, Entry>,
}

impl RouteGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// One reading of `kind`, already bounded or not, read at `now_ms` (node clock) from `origin`. Resolved here, once (note 9). Returns
    /// the row to send now, if any.
    #[allow(clippy::too_many_arguments)] // each is one fact of the observation; a struct for one call would only rename them
    pub fn offer(
        &mut self,
        now: Instant,
        now_ms: u64,
        kind: &str,
        raw: &QuotaRaw,
        source: &'static str,
        origin: &Origin,
        login_since: Option<u64>,
        group_of: GroupOf,
    ) -> Option<QuotaRouteObserved> {
        let sample = raw.bound(now_ms)?;
        let observed_ms = raw.line_ms.map_or(now_ms, |t| t.min(now_ms));
        let (route, attribution) = resolve(kind, origin, observed_ms, login_since, group_of);
        // Thresholds are whole percentages. Truncate the validated reading so 99.6% still has capacity.
        let level = level(raw.percent.clamp(0.0, 100.0) as u32);
        let row = event(
            &route,
            attribution,
            kind,
            &sample,
            level,
            observed_ms,
            source,
        );
        let key: Key = (route, attribution, kind.to_string(), sample.window);
        if !self.rows.contains_key(&key) {
            self.make_room();
        }
        let entry = self.rows.entry(key).or_insert(Entry {
            sent: None,
            waiting: None,
            newest_ms: 0,
            touched: now,
        });
        entry.touched = now;
        if observed_ms < entry.newest_ms {
            return None;
        }
        entry.newest_ms = observed_ms;
        let numbers = (level, sample.resets_at_ms);
        if entry.sent.as_ref().map(|(n, _, _)| *n) == Some(numbers) {
            entry.waiting = None;
            return None;
        }
        let due = entry
            .sent
            .as_ref()
            .is_none_or(|(_, at, _)| now.saturating_duration_since(*at) >= MIN_GAP);
        if !due {
            entry.waiting = Some(row);
            return None;
        }
        entry.sent = Some((numbers, now, row.clone()));
        entry.waiting = None;
        Some(row)
    }

    /// The rows that waited for their time and whose time has come, in a stable order.
    pub fn due(&mut self, now: Instant) -> Vec<QuotaRouteObserved> {
        let mut ready: Vec<(Key, QuotaRouteObserved)> = Vec::new();
        for (key, e) in &mut self.rows {
            let Some(row) = e.waiting.take() else {
                continue;
            };
            if e.sent
                .as_ref()
                .is_none_or(|(_, at, _)| now.saturating_duration_since(*at) >= MIN_GAP)
            {
                let numbers = (level_of(&row), row.resets_at_ms);
                e.sent = Some((numbers, now, row.clone()));
                ready.push((key.clone(), row));
            } else {
                e.waiting = Some(row);
            }
        }
        ready.sort_by(|a, b| a.0.cmp(&b.0));
        ready.into_iter().map(|(_, r)| r).collect()
    }

    /// The last row sent of each route and window, as it was observed (its own time and route, never resolved again), in a stable order:
    /// what a hub that newly agreed on the capability is told once, so a steady reading does not wait for its next change.
    pub fn again(&self) -> Vec<QuotaRouteObserved> {
        let mut rows: Vec<(&Key, &QuotaRouteObserved)> = self
            .rows
            .iter()
            .filter_map(|(k, e)| e.sent.as_ref().map(|(_, _, r)| (k, r)))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        rows.into_iter().map(|(_, r)| r.clone()).collect()
    }

    fn make_room(&mut self) {
        if self.rows.len() < MAX_ENTRIES {
            return;
        }
        if let Some(oldest) = self
            .rows
            .iter()
            .min_by_key(|(_, e)| e.touched)
            .map(|(k, _)| k.clone())
        {
            self.rows.remove(&oldest);
        }
    }
}

fn level_of(row: &QuotaRouteObserved) -> &'static str {
    match row.level.as_str() {
        "exhausted" => "exhausted",
        "critical" => "critical",
        "low" => "low",
        _ => "ok",
    }
}

/// Built field by field from the bounded sample and the resolved route: nothing else of what the tool wrote can reach it, and no
/// percent is set in slice 1.
fn event(
    route: &str,
    attribution: &'static str,
    kind: &str,
    s: &QuotaSample,
    level: &'static str,
    observed_ms: u64,
    source: &'static str,
) -> QuotaRouteObserved {
    QuotaRouteObserved {
        route: route.to_string(),
        kind: kind.to_string(),
        window: s.window.clone(),
        level: level.to_string(),
        percent: None,
        resets_at_ms: s.resets_at_ms,
        observed_at_ms: observed_ms,
        attribution: attribution.to_string(),
        source: source.to_string(),
    }
}

/// One tick of the node's supervision: the file readings (`usage_files`, with their tool) and the status-line reports (with the account
/// each run was launched with) are resolved and paced; what is due goes out only while the connected hub agreed (`agreed`, from
/// [`HubAgreement::current`]). With no agreeing hub nothing is returned, and nothing is queued: the gate keeps the last row of each
/// route, which a newly agreeing hub is told once ([`RouteGate::again`]). `accounts`: the node's named accounts, read only when a file
/// reading needs them; an unreadable list counts as having named accounts (`mixed`). `login_since(kind)`: what the node knows of the
/// identity of that kind's default login (`resolve`).
#[allow(clippy::too_many_arguments)] // each is one input of the tick; the node passes them from its own variables
pub fn tick(
    gate: &mut RouteGate,
    told: &mut u64,
    agreed: u64,
    (now, now_ms): (Instant, u64),
    file: &[(String, QuotaRaw)],
    status: &[crate::supervisor::QuotaReport],
    accounts: Option<&crate::accounts::AccountStore>,
    login_since: &dyn Fn(&str) -> Option<u64>,
    group_of: GroupOf,
) -> Vec<QuotaRouteObserved> {
    let named = if file.is_empty() {
        None
    } else {
        Some(accounts.map(|a| a.list().map(|l| l.into_iter().map(|a| a.kind).collect())))
    };
    let named_accounts = |kind: &str| -> bool {
        match &named {
            Some(Some(Ok(kinds))) => {
                let kinds: &Vec<String> = kinds;
                kinds.iter().any(|k| k == kind)
            }
            Some(Some(Err(_))) => true,
            _ => false,
        }
    };
    tick_with(
        gate,
        told,
        agreed,
        (now, now_ms),
        file,
        status,
        &named_accounts,
        login_since,
        group_of,
    )
}

/// [`tick`] with the named-account question answered by `named_accounts(kind)`.
#[allow(clippy::too_many_arguments)] // as `tick`
pub fn tick_with(
    gate: &mut RouteGate,
    told: &mut u64,
    agreed: u64,
    (now, now_ms): (Instant, u64),
    file: &[(String, QuotaRaw)],
    status: &[crate::supervisor::QuotaReport],
    named_accounts: &dyn Fn(&str) -> bool,
    login_since: &dyn Fn(&str) -> Option<u64>,
    group_of: GroupOf,
) -> Vec<QuotaRouteObserved> {
    let mut out = Vec::new();
    for (kind, raw) in file {
        let origin = Origin::File {
            named_accounts: named_accounts(kind),
        };
        out.extend(gate.offer(
            now,
            now_ms,
            kind,
            raw,
            SOURCE_FILE,
            &origin,
            login_since(kind),
            group_of,
        ));
    }
    for r in status {
        let origin = Origin::Run {
            account: r.account.clone(),
        };
        out.extend(gate.offer(
            now,
            now_ms,
            &r.kind,
            &r.raw,
            SOURCE_STATUS_LINE,
            &origin,
            login_since(&r.kind),
            group_of,
        ));
    }
    out.extend(gate.due(now));
    if agreed == 0 {
        return Vec::new();
    }
    if agreed != *told {
        *told = agreed;
        return gate.again();
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // unwrap and expect are allowed in tests
mod tests;
