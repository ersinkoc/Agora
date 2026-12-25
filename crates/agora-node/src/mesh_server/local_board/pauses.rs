//! ADR-0169 Amendment E decision 6: why the machine refused the check a paused run of this node's own board stands at (`confinement`,
//! `checkout`, `start`), kept through a restart so that the card goes on saying it.
//!
//! Kept in a file beside the board's store, [`FILE`], never in the store, as a card's history is ([`super::history`]): an older release
//! refuses a store with a field it does not know, and never opens this file. An entry is bound to one pause by the digest of the flow's
//! stored form in it, which holds when each check of the last hour was sent, so what is left of an earlier pause never speaks for a later
//! one. Written after the store's commit, best effort: a crash between the two, a damaged file or an entry of another pause costs the
//! word only, and the card says `refused`, which is true.

use std::collections::BTreeMap;
use std::path::Path;

use agora_mesh::flow_drive::CheckRefusal;
use serde::{Deserialize, Serialize};

use super::flows::{self, ProjectFlows, StoredFlow};

/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-pauses.json";
/// The file is read up to this many bytes; a larger one is no file of ours (an entry is about 100 bytes, one for each paused flow).
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The digest of a paused flow's stored form, in hex, to the reason's word.
pub(super) type Reasons = BTreeMap<String, String>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    refused: Reasons,
}

fn digest(flow: &StoredFlow) -> Option<String> {
    let bytes = serde_json::to_vec(flow).ok()?;
    let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
    Some(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

/// What the file holds for `flows` now: an entry for each run paused over a refused check whose reason is known.
fn of(flows: &BTreeMap<String, ProjectFlows>) -> Reasons {
    if !flows
        .values()
        .flat_map(BTreeMap::values)
        .any(|rt| why(rt).is_some())
    {
        return Reasons::new();
    }
    flows
        .values()
        .flat_map(BTreeMap::values)
        .zip(flows::store(flows))
        .filter_map(|(rt, stored)| Some((digest(&stored)?, why(rt)?.word().to_owned())))
        .collect()
}

fn why(rt: &flows::FlowRuntime) -> Option<CheckRefusal> {
    (rt.run.as_ref()?.paused == Some(agora_core::flow_run::Pause::Refused))
        .then_some(rt.refused_why)
        .flatten()
}

/// Puts the reasons the file beside `store` holds on the paused runs they are of. Returns what the file holds, for [`keep`].
pub(super) fn restore(store: &Path, flows: &mut BTreeMap<String, ProjectFlows>) -> Option<Reasons> {
    let path = store.with_file_name(FILE);
    let held = match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
        Ok(bytes) => serde_json::from_slice::<File>(&bytes).ok()?.refused,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reasons::new(),
        Err(_) => return None,
    };
    let stored = flows::store(flows);
    for (rt, stored) in flows
        .values_mut()
        .flat_map(BTreeMap::values_mut)
        .zip(stored)
    {
        let paused = rt.run.as_ref().and_then(|r| r.paused);
        if paused == Some(agora_core::flow_run::Pause::Refused) {
            rt.refused_why = digest(&stored)
                .and_then(|d| held.get(&d))
                .and_then(|w| CheckRefusal::of(w));
        }
    }
    Some(held)
}

/// After a commit of `store`: the file says what `flows` hold now, written only when that changed (`held`, what it holds; `None` when that
/// is not known). A write that fails is tried again at the next commit.
pub(super) fn keep(
    store: &Path,
    flows: &BTreeMap<String, ProjectFlows>,
    held: &mut Option<Reasons>,
) {
    let now = of(flows);
    if held.as_ref() == Some(&now) {
        return;
    }
    let file = File { refused: now };
    let Ok(bytes) = serde_json::to_vec(&file) else {
        return;
    };
    match agora_platform::write_private_durable(&store.with_file_name(FILE), &bytes) {
        Ok(()) => *held = Some(file.refused),
        Err(e) => crate::log_line!("flow: why a flow is paused could not be kept: {e}"),
    }
}
