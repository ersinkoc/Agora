//! A byte form of the view, for a checkpoint (ADR-0135 decision 2, t-6820).
//!
//! Every struct is written by [`snap_struct!`], which destructures it without `..`: a field added to the view makes this file fail to
//! compile until it is listed, so a checkpoint cannot silently miss a field. The form is private to this build (a version tag guards it).
// `crate::hub::replay_checkpoint` writes and restores it; a changed field list needs a new `FORMAT` there.
// `put_view` and `get_view` are for the tests only.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use prost::Message;

/// Bytes being read: every `get` takes what it needs and fails on a short or malformed input, never panics.
pub(crate) struct Reader<'a> {
    pub(crate) bytes: &'a [u8],
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.bytes.len() < n {
            return None;
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Some(head)
    }
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let b = *self.take(1)?.first()?;
            value |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    /// A length that cannot be larger than what is left (a count of items of at least one byte each).
    fn len(&mut self) -> Option<usize> {
        let n = usize::try_from(self.varint()?).ok()?;
        (n <= self.bytes.len()).then_some(n)
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub(crate) trait Snap: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader) -> Option<Self>;
}

macro_rules! snap_uint {
    ($($t:ty),*) => {$(
        impl Snap for $t {
            fn put(&self, out: &mut Vec<u8>) { put_varint(out, u64::from(*self)); }
            fn get(r: &mut Reader) -> Option<Self> { Self::try_from(r.varint()?).ok() }
        }
    )*};
}
snap_uint!(u8, u32, u64);

impl Snap for i32 {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, u64::from(*self as u32)); // two's complement as u32: exact round trip
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(u32::try_from(r.varint()?).ok()? as i32)
    }
}
impl Snap for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn get(r: &mut Reader) -> Option<Self> {
        match *r.take(1)?.first()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl Snap for String {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, self.len() as u64);
        out.extend_from_slice(self.as_bytes());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.len()?;
        String::from_utf8(r.take(n)?.to_vec()).ok()
    }
}
impl<T: Snap> Snap for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Some(v) => {
                out.push(1);
                v.put(out);
            }
            None => out.push(0),
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        match *r.take(1)?.first()? {
            0 => Some(None),
            1 => Some(Some(T::get(r)?)),
            _ => None,
        }
    }
}
impl<T: Snap> Snap for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, self.len() as u64);
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.len()?;
        (0..n).map(|_| T::get(r)).collect()
    }
}
impl<T: Snap + Ord> Snap for BTreeSet<T> {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, self.len() as u64);
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.len()?;
        (0..n).map(|_| T::get(r)).collect()
    }
}
impl<K: Snap + Ord, V: Snap> Snap for BTreeMap<K, V> {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, self.len() as u64);
        for (k, v) in self {
            k.put(out);
            v.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.len()?;
        (0..n).map(|_| Some((K::get(r)?, V::get(r)?))).collect()
    }
}
impl<T: Snap> Snap for Arc<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        T::get(r).map(Arc::new)
    }
}
impl<A: Snap, B: Snap> Snap for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some((A::get(r)?, B::get(r)?))
    }
}
impl<A: Snap, B: Snap, C: Snap> Snap for (A, B, C) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
        self.2.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some((A::get(r)?, B::get(r)?, C::get(r)?))
    }
}
impl Snap for [u8; 16] {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(self);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        r.take(16)?.try_into().ok()
    }
}

/// A protobuf message of the schema: its own encoding, length first.
macro_rules! snap_pb {
    ($($t:ty),*) => {$(
        impl Snap for $t {
            fn put(&self, out: &mut Vec<u8>) {
                put_varint(out, self.encoded_len() as u64);
                self.encode_raw(out);
            }
            fn get(r: &mut Reader) -> Option<Self> {
                let n = r.len()?;
                <$t as Message>::decode(r.take(n)?).ok()
            }
        }
    )*};
}

/// A view struct: every field, none left out (the destructuring has no `..`).
macro_rules! snap_struct {
    ($t:ty { $($f:ident),* $(,)? }) => {
        impl Snap for $t {
            fn put(&self, out: &mut Vec<u8>) {
                let Self { $($f),* } = self;
                $( Snap::put($f, out); )*
            }
            fn get(r: &mut Reader) -> Option<Self> {
                Some(Self { $($f: Snap::get(r)?),* })
            }
        }
    };
}

/// A prost enum stored as its number.
macro_rules! snap_enum {
    ($($t:ty),*) => {$(
        impl Snap for $t {
            fn put(&self, out: &mut Vec<u8>) { Snap::put(&(*self as i32), out); }
            fn get(r: &mut Reader) -> Option<Self> { <$t>::try_from(<i32 as Snap>::get(r)?).ok() }
        }
    )*};
}

use super::{
    AgentView, ApprovalView, InterruptedView, MachineView, NodeView, SessionView, TerminalView,
    WorktreeView,
};
use agora_protocol::v1::{
    AgentActivity, AgentCommands, AgentResources, AgentSessionConfig, AgentSessionOptions,
    AgentState, AgentsPauseChanged, BrowserSeen, DiskUsage, JobChanged, NodeTyping,
    SshTunnelChanged, StandbyReadyChanged,
};

snap_pb!(
    AgentActivity,
    BrowserSeen,
    AgentResources,
    AgentCommands,
    AgentSessionConfig,
    AgentSessionOptions,
    DiskUsage,
    JobChanged,
    AgentsPauseChanged,
    NodeTyping,
    StandbyReadyChanged,
    SshTunnelChanged
);
snap_enum!(AgentState);

snap_struct!(super::pauses::PausedView {
    at_ms,
    pause_id,
    code
});
snap_struct!(MachineView {
    cpu_count,
    cpu_busy_permille,
    memory_total_bytes,
    memory_available_bytes,
    disks,
    workspaces_bytes,
    at_ms
});
snap_struct!(NodeView {
    hostname,
    display_name,
    os,
    build,
    binary,
    release_target,
    update_channel,
    update_auto,
    update_auto_off,
    online,
    agents_running,
    terminals_open,
    memory_used_bytes,
    last_event_ms,
    link_generation,
    forgotten,
    machine,
    capabilities,
    missing_projects,
    root_step,
    agent_namespaces,
    confinement,
    typing,
    standby_ready,
    ssh_tunnel,
    pauses,
    cert_ends_at_ms,
    jobs
});
snap_struct!(TerminalView {
    node_id,
    agent_id,
    title
});
snap_struct!(ApprovalView {
    agent_id,
    action,
    detail,
    expires_at_ms,
    requested_at_ms,
    scopes,
    always_label,
    always_option_id,
    signed_detail
});
snap_struct!(WorktreeView {
    checkout_id,
    path,
    branch,
    files_changed,
    insertions,
    deletions,
    head_commit
});
snap_struct!(InterruptedView {
    resumable,
    at_ms,
    folder,
    still_running,
    not_brought_back,
    not_brought_back_code
});
snap_struct!(SessionView {
    options,
    config,
    commands,
    context_tokens,
    context_window,
    cost_micros,
    currency
});
snap_struct!(AgentView {
    run_id,
    started_seq,
    run_since,
    awaiting_restart_start,
    node_id,
    project_id,
    worktree_id,
    kind,
    state,
    reported,
    session_id,
    running,
    exit_code,
    input_tokens,
    output_tokens,
    model,
    forgotten,
    session,
    parent_agent_id,
    parent_node_id,
    parent_node_agent_id,
    launch_options,
    skips_permissions,
    resume_permission_reason,
    launch_settings,
    confinement,
    confinement_on_restart,
    kept,
    restart,
    account_id,
    interrupted,
    paused,
    always_allowed,
    runs_inside,
    shared_items,
    unread_messages,
    unread_since_ms,
    unread_keys,
    unread_wake_reason,
    unread_wake_outcome,
    unread_wake_turn,
    unread_box,
    mesh_reach,
    mesh_reach_reason,
    resources,
    browsers,
    carried_since,
    first_run,
    state_since_ms,
    resumed,
    activity,
    activity_version
});

impl Snap for u16 {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, u64::from(*self));
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Self::try_from(r.varint()?).ok()
    }
}
impl Snap for usize {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, *self as u64);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Self::try_from(r.varint()?).ok()
    }
}
impl<T: Snap> Snap for Box<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        T::get(r).map(Box::new)
    }
}
impl Snap for Arc<str> {
    fn put(&self, out: &mut Vec<u8>) {
        self.as_ref().to_string().put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        String::get(r).map(Arc::from)
    }
}
impl<T: Snap> Snap for VecDeque<T> {
    fn put(&self, out: &mut Vec<u8>) {
        put_varint(out, self.len() as u64);
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.len()?;
        (0..n).map(|_| T::get(r)).collect()
    }
}

use super::local_boards::LocalBoardView;
use super::quota_routes::RowKey;
use super::teams::TeamView;
use super::{Early, KeptMessage, MessageRings, Ring, TaskView, View};
use crate::github::DeliveryHistory;
use crate::standby::Kept;
use agora_protocol::v1::{
    AgentQuotaObserved, AgentSignInRequired, Event, FlowChanged, FlowUse, GitHubDeliveryObserved,
    GitHubStateReported, HubRecord, LocalTaskBoardRow, LocalTaskBoardState, QuotaRouteObserved,
    StandbyGrant, TaskAnchor, TaskCheckpoint, TaskFields, TaskFlowRun, TaskHandoffDeliveryChanged,
    TaskHistoryEntry, TaskPickedUp, TaskReview, TaskTransferRecord, TeamGrant, TeamRefusal,
    WorkspaceHeldChanged, WorkspaceRegistered,
};

snap_pb!(
    TaskHistoryEntry,
    AgentQuotaObserved,
    AgentSignInRequired,
    Event,
    FlowChanged,
    FlowUse,
    GitHubDeliveryObserved,
    GitHubStateReported,
    HubRecord,
    LocalTaskBoardRow,
    QuotaRouteObserved,
    StandbyGrant,
    TaskAnchor,
    TaskCheckpoint,
    TaskFields,
    TaskFlowRun,
    TaskHandoffDeliveryChanged,
    TaskPickedUp,
    TaskReview,
    TaskTransferRecord,
    TeamGrant,
    TeamRefusal,
    WorkspaceHeldChanged,
    WorkspaceRegistered
);
snap_enum!(LocalTaskBoardState);

snap_struct!(TaskView {
    legacy_writer,
    board_revision,
    assignment_revision,
    board_position,
    project_id,
    title,
    owner,
    done,
    parent_task_id,
    fields,
    anchor,
    pickup_eligible,
    picked_up,
    owner_hidden,
    checkpoint,
    last_transfer,
    flow_run,
    reviews
});
snap_struct!(LocalBoardView {
    revision,
    adopted_at,
    state,
    team_only,
    tasks,
    touched
});
snap_struct!(TeamView {
    version,
    members,
    grant
});
snap_struct!(RowKey {
    node,
    route,
    attribution,
    kind,
    window
});
snap_struct!(Kept { grant, taken_at_ms });
snap_struct!(DeliveryHistory {
    latest_position,
    receipts
});
snap_struct!(Early {
    first_seq,
    last_at_ms,
    bytes,
    events
});
snap_struct!(KeptMessage {
    pos,
    event,
    size,
    by_sender,
    sender
});
snap_struct!(Ring { entries, bytes });
snap_struct!(MessageRings {
    projects,
    unplaced,
    index,
    bytes
});

snap_struct!(View {
    tasks,
    archived_tasks,
    legacy_retirements,
    process_runs,
    legacy_shadowed,
    local_boards,
    teams,
    github,
    github_deliveries,
    task_reviews,
    review_projects,
    handoff_deliveries,
    leases,
    workspaces,
    workspace_held,
    agent_workspaces,
    nodes,
    node_starts,
    checkouts,
    worktrees,
    agents,
    early,
    activity_version,
    hub_record,
    standby_grants,
    standby_following,
    team_refusals,
    flows,
    flow_use,
    flows_beside,
    board_changed,
    sign_ins,
    terminals,
    approvals,
    resolved_approvals,
    trusted_devices,
    remembered_at,
    local_board_adopted_at,
    distrusted_until,
    quota,
    quota_routes,
    messages,
    spellings
});

/// The checkpoint's bytes for `view`.
pub(crate) fn put_view(view: &View) -> Vec<u8> {
    let mut out = Vec::new();
    view.put(&mut out);
    out
}

/// The view `bytes` hold, or `None` for anything short, bent or with bytes left over.
pub(crate) fn get_view(bytes: &[u8]) -> Option<View> {
    let mut r = Reader { bytes };
    let view = View::get(&mut r)?;
    r.bytes.is_empty().then_some(view)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Spike: the whole view of a real log (`AGORA_MEASURE_DB`): bytes, time to write, time to read, equal on the way back.
    #[test]
    #[ignore]
    fn zz_spike_whole_view_round_trips_on_the_real_log() {
        let src = std::env::var("AGORA_MEASURE_DB").unwrap();
        let store = crate::store::SqliteStore::open(std::path::Path::new(&src)).unwrap();
        let t = std::time::Instant::now();
        let (view, pos) = View::rebuild(&store).unwrap();
        let rebuild = t.elapsed();
        let t = std::time::Instant::now();
        let bytes = put_view(&view);
        let put = t.elapsed();
        let t = std::time::Instant::now();
        let back = get_view(&bytes).expect("reads back");
        let get = t.elapsed();
        assert!(
            back == view,
            "the view read back differs from the one written"
        );
        println!(
            "MEASURE spike: pos {pos}; rebuild {:.0} ms; view {} bytes; write {:.1} ms; read {:.1} ms",
            rebuild.as_secs_f64() * 1000.0,
            bytes.len(),
            put.as_secs_f64() * 1000.0,
            get.as_secs_f64() * 1000.0
        );
    }

    /// A store that shows only the first `cap` positions of another (a log as it was at that position).
    struct Capped<'a>(&'a crate::store::SqliteStore, u64);

    impl crate::store::EventStore for Capped<'_> {
        fn append(
            &self,
            p: &str,
            s: u64,
            a: u64,
            b: &[u8],
        ) -> Result<crate::store::Append, crate::store::StoreError> {
            self.0.append(p, s, a, b)
        }
        fn append_resync(
            &self,
            p: &str,
            s: u64,
            a: u64,
            b: &[u8],
            r: u64,
        ) -> Result<crate::store::Append, crate::store::StoreError> {
            self.0.append_resync(p, s, a, b, r)
        }
        fn append_resent(
            &self,
            p: &str,
            s: u64,
            a: u64,
            b: &[u8],
            r: Option<u64>,
            same: &dyn Fn(&[u8]) -> bool,
        ) -> Result<crate::store::Append, crate::store::StoreError> {
            self.0.append_resent(p, s, a, b, r, same)
        }
        fn acked(&self, p: &str) -> Result<u64, crate::store::StoreError> {
            self.0.acked(p)
        }
        fn events_after(
            &self,
            after: u64,
            limit: usize,
        ) -> Result<Vec<crate::store::StoredEvent>, crate::store::StoreError> {
            let mut v = self.0.events_after(after, limit)?;
            v.retain(|e| e.pos <= self.1);
            Ok(v)
        }
        fn setting(&self, k: &str) -> Result<Option<Vec<u8>>, crate::store::StoreError> {
            self.0.setting(k)
        }
        fn set_setting(&self, k: &str, v: &[u8]) -> Result<(), crate::store::StoreError> {
            self.0.set_setting(k, v)
        }
    }

    /// The cut-point equality (t-6820): a view rebuilt to a position, written, read back and carried to the end equals the view of the whole
    /// log, at the first event, around a forged event, inside a held-early window, and at the last. On a real log (`AGORA_MEASURE_DB`).
    #[test]
    #[ignore]
    fn zz_checkpoint_and_tail_equal_the_whole_log_at_every_cut() {
        use crate::store::EventStore;
        use prost::Message as _;
        let src = std::env::var("AGORA_MEASURE_DB").unwrap();
        let store = crate::store::SqliteStore::open(std::path::Path::new(&src)).unwrap();
        let (whole, last) = View::rebuild(&store).unwrap();
        let (mut forged_at, mut early_at) = (Vec::new(), None);
        let mut walk = View::default();
        let mut pos = 0;
        loop {
            let batch = store.events_after(pos, 1000).unwrap();
            if batch.is_empty() {
                break;
            }
            for e in batch {
                pos = e.pos;
                if let Ok(ev) = agora_protocol::v1::Event::decode(e.payload.as_slice()) {
                    if crate::projection::is_forged(&ev) && forged_at.len() < 3 {
                        forged_at.push(pos);
                    }
                    if walk.brings_back(&ev) {
                        walk.remembered_at = pos;
                    }
                    walk.apply_at(pos, &ev);
                    if early_at.is_none() && !walk.early.is_empty() {
                        early_at = Some(pos);
                    }
                }
            }
        }
        let mut cuts = vec![1, 2, 1000, 1001, last / 3, last / 2, last - 1, last];
        for f in &forged_at {
            cuts.extend([f - 1, *f, f + 1]);
        }
        cuts.extend(early_at);
        println!("MEASURE cuts {cuts:?} (forged at {forged_at:?}, early window at {early_at:?})");
        for cut in cuts {
            let (head, head_pos) = View::rebuild(&Capped(&store, cut)).unwrap();
            let bytes = put_view(&head);
            let restored = get_view(&bytes).expect("reads back");
            assert!(restored == head, "round trip differs at {cut}");
            let (carried, end, read) =
                View::rebuild_from(&store, Some((restored, head_pos)), |_| {}).unwrap();
            assert_eq!(end, last);
            assert!(
                carried == whole,
                "checkpoint at {cut} plus {read} events differs from the whole log"
            );
        }
        println!("MEASURE every cut equal");
    }

    /// Every cut of a small log with a forged event and a node that is heard of twice: the checkpoint carried over the rest equals the whole.
    #[test]
    fn a_checkpoint_at_any_position_of_a_small_log_plus_the_tail_equals_the_whole() {
        use crate::store::EventStore;
        use agora_protocol::v1::event::Body;
        use agora_protocol::v1::{AgentState, Event, LegacyTaskRetired};
        use prost::Message as _;
        let store = crate::store::SqliteStore::open_in_memory().unwrap();
        let forged = Event {
            producer_id: "n1".into(),
            seq: 3,
            body: Some(Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "n1".into(),
                source_task_id: "t-1".into(),
                shared_task_id: "t-2".into(),
            })),
            ..Default::default()
        };
        assert!(crate::projection::is_forged(&forged));
        let events = [
            crate::projection::tests::ev("n1", 1, crate::projection::tests::started("a")),
            crate::projection::tests::ev(
                "n1",
                2,
                crate::projection::tests::state("a", AgentState::Working, true),
            ),
            forged,
            crate::projection::tests::ev(
                "n1",
                4,
                crate::projection::tests::state("a", AgentState::Idle, true),
            ),
            crate::projection::tests::ev(
                "n1",
                5,
                crate::projection::tests::state("a", AgentState::Working, true),
            ),
        ];
        for e in &events {
            store
                .append(&e.producer_id, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
        }
        let (whole, last) = View::rebuild(&store).unwrap();
        assert!(
            whole.distrusted_until == last,
            "the forged event distrusts the view up to the end"
        );
        for cut in 0..=last {
            let (head, head_pos) = View::rebuild(&Capped(&store, cut)).unwrap();
            let restored = get_view(&put_view(&head)).expect("reads back");
            assert!(restored == head, "round trip differs at {cut}");
            let (carried, end, _) =
                View::rebuild_from(&store, Some((restored, head_pos)), |_| {}).unwrap();
            assert_eq!(end, last);
            assert!(
                carried == whole,
                "checkpoint at {cut} differs from the whole log"
            );
        }
    }

    #[test]
    fn a_short_or_bent_checkpoint_reads_as_none() {
        let bytes = put_view(&View::default());
        assert!(get_view(&bytes).is_some());
        for cut in 0..bytes.len() {
            assert!(get_view(&bytes[..cut]).is_none(), "{cut}");
        }
        let mut more = bytes.clone();
        more.push(0);
        assert!(get_view(&more).is_none(), "bytes left over");
    }
}
