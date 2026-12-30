//! ADR-0169 Amendment E decision 6: why the machine refused the check a paused run of this node's own board stands at (`confinement`,
//! `checkout`, `start`), kept through a restart so that the card goes on saying it.
//!
//! Kept in a file beside the board's store, [`FILE`], never in the store, as a card's history is ([`super::history`]): an older release
//! refuses a store with a field it does not know, and never opens this file. An entry is bound to one pause by the digest of the flow's
//! stored form in it, which holds when each check of the last hour was sent, so what is left of an earlier pause never speaks for a later
//! one. Written after the store's commit, best effort: a crash between the two, a damaged file or an entry of another pause costs the
//! word only, and the card says `refused`, which is true.
//!
//! [`REPORTS`] is the same for each run in hand and the report it went on from (Amendment F): what is lost there costs that a no takes no
//! report back, and the run pauses, as it did before. A file of its own, since a release with the first one refuses a field more in it.

use std::collections::BTreeMap;
use std::path::Path;

use agora_core::flow_run::Pause;
use agora_mesh::flow_drive::CheckRefusal;

use super::flows::{self, FlowRuntime, ProjectFlows, StoredFlow};

/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-pauses.json";
/// The file of the runs' reports.
pub(super) const REPORTS: &str = "local-task-board-reports.json";
/// The file is read up to this many bytes; a larger one is no file of ours (an entry is about 100 bytes, one for each paused flow).
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The digest of a flow's stored form, in hex, to the word kept of it.
pub(super) type Reasons = BTreeMap<String, String>;

fn digest(flow: &StoredFlow) -> Option<String> {
    let bytes = serde_json::to_vec(flow).ok()?;
    let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
    Some(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

/// One of the files: its name and field, what it says of a run, and how that goes back on it.
pub(super) struct Beside {
    file: &'static str,
    /// The one field in it.
    field: &'static str,
    said: fn(&FlowRuntime) -> Option<String>,
    read: fn(&mut FlowRuntime, &str),
}

pub(super) const WHY_REFUSED: Beside = Beside {
    file: FILE,
    field: "refused",
    said: |rt| {
        let paused = rt.run.as_ref()?.paused == Some(Pause::Refused);
        let why = rt.refused_why.filter(|_| paused)?;
        Some(why.word().to_owned())
    },
    read: |rt, word| {
        if rt.run.as_ref().and_then(|run| run.paused) == Some(Pause::Refused) {
            rt.refused_why = CheckRefusal::of(word);
        }
    },
};

pub(super) const OF_REPORTS: Beside = Beside {
    file: REPORTS,
    field: "reports",
    said: FlowRuntime::said_of_report,
    read: FlowRuntime::read_of_report,
};

impl Beside {
    /// What the file holds for `flows` now: an entry for each run there is a word of.
    fn of(&self, flows: &BTreeMap<String, ProjectFlows>) -> Reasons {
        flows
            .iter()
            .flat_map(|(project, runs)| runs.values().map(move |runs| (project, runs)))
            .flat_map(|(project, runs)| runs.rows().into_iter().map(move |rt| (project, rt)))
            .filter_map(|(project, rt)| {
                let said = (self.said)(&rt)?;
                Some((digest(&flows::store_one(project, &rt))?, said))
            })
            .collect()
    }

    /// Puts what the file beside `store` holds on the runs it is of. Returns what the file holds, for [`Self::keep`].
    pub(super) fn restore(
        &self,
        store: &Path,
        flows: &mut BTreeMap<String, ProjectFlows>,
    ) -> Option<Reasons> {
        let path = store.with_file_name(self.file);
        let held = match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
            Ok(bytes) => serde_json::from_slice::<BTreeMap<String, Reasons>>(&bytes)
                .ok()?
                .remove(self.field)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reasons::new(),
            Err(_) => return None,
        };
        if held.is_empty() {
            return Some(held);
        }
        for (project, runs) in flows.iter_mut() {
            for runs in runs.values_mut() {
                runs.each_run(|rt| {
                    let said = digest(&flows::store_one(project, rt)).and_then(|d| held.get(&d));
                    if let Some(said) = said {
                        (self.read)(rt, said);
                    }
                });
            }
        }
        Some(held)
    }

    /// After a commit of `store`: the file says what `flows` hold now, written only when that changed (`held`, what it holds; `None` when
    /// that is not known). A write that fails is tried again at the next commit.
    pub(super) fn keep(
        &self,
        store: &Path,
        flows: &BTreeMap<String, ProjectFlows>,
        held: &mut Option<Reasons>,
    ) {
        let now = self.of(flows);
        if held.as_ref() == Some(&now) {
            return;
        }
        let Ok(bytes) = serde_json::to_vec(&BTreeMap::from([(self.field, &now)])) else {
            return;
        };
        match agora_platform::write_private_durable(&store.with_file_name(self.file), &bytes) {
            Ok(()) => *held = Some(now),
            Err(e) => crate::log_line!("flow: {} could not be kept: {e}", self.file),
        }
    }
}
