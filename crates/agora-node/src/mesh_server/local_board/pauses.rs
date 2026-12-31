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
//! What it would lose costs more: a person's Return of a report that got a no would go the check's way. So before each commit of the store
//! it also holds the words the commit brings ([`Beside::keep_ahead`]), beside the ones it held, and a stop between the store's write and
//! the file's leaves a word for whichever store was left (t-18489). Its form is the same, and an older release reads it as before.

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
    pub(super) fn of(&self, flows: &BTreeMap<String, ProjectFlows>) -> Reasons {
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
        let held = self.read(store)?;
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

    /// t-18489: where the board does not know what the file holds (`held` is `None`, a read failed), the file is read again before it
    /// is written. Read, each run of `flows` it has a word of, by the digest, that knows no word itself takes it (one that does knows a
    /// newer one), and all it holds joins `kept`, as the store committed last may need any of it. Still unreadable, `held` stays `None`
    /// and nothing is written over it: unreadable is not empty. A file that reads but is not ours holds nothing to keep.
    pub(super) fn read_late(
        &self,
        store: &Path,
        flows: &mut BTreeMap<String, ProjectFlows>,
        held: &mut Option<Reasons>,
        kept: &mut Reasons,
    ) {
        if held.is_some() {
            return;
        }
        let path = store.with_file_name(self.file);
        let read = match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
            Ok(bytes) => serde_json::from_slice::<BTreeMap<String, Reasons>>(&bytes)
                .ok()
                .and_then(|mut file| file.remove(self.field))
                .unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reasons::new(),
            Err(_) => return,
        };
        for (project, runs) in flows.iter_mut() {
            for runs in runs.values_mut() {
                runs.each_run(|rt| {
                    if (self.said)(rt).is_some() {
                        return;
                    }
                    let said = digest(&flows::store_one(project, rt)).and_then(|d| read.get(&d));
                    if let Some(said) = said {
                        (self.read)(rt, said);
                    }
                });
            }
        }
        kept.extend(read.clone());
        *held = Some(read);
    }

    /// t-18489: before a commit of `store` that brings `flows`, the file holds their words as well as `kept`, the words of the store
    /// committed last ([`Self::of`] then), so a stop between the store's write and [`Self::keep`] leaves a word for whichever store is
    /// left. A word of the same stored run that changed is the new one: the run is the same in both stores, and what the board says now is
    /// newer. The file holds no more than the words of two stores, also when the store's writes keep failing. Nothing is written while
    /// `held` is `None` ([`Self::read_late`]). Best effort, as [`Self::keep`]: a write that fails leaves the file as it was.
    pub(super) fn keep_ahead(
        &self,
        store: &Path,
        flows: &BTreeMap<String, ProjectFlows>,
        held: &mut Option<Reasons>,
        kept: &Reasons,
    ) {
        if held.is_none() {
            return;
        }
        let mut both = kept.clone();
        both.extend(self.of(flows));
        if held.as_ref() == Some(&both) {
            return;
        }
        self.write(store, both, held);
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
        self.write(store, now, held);
    }

    /// What the file beside `store` holds: empty when there is none, `None` when it cannot be read.
    fn read(&self, store: &Path) -> Option<Reasons> {
        let path = store.with_file_name(self.file);
        match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
            Ok(bytes) => serde_json::from_slice::<BTreeMap<String, Reasons>>(&bytes)
                .ok()?
                .remove(self.field),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Reasons::new()),
            Err(_) => None,
        }
    }

    fn write(&self, store: &Path, words: Reasons, held: &mut Option<Reasons>) {
        let Ok(bytes) = serde_json::to_vec(&BTreeMap::from([(self.field, &words)])) else {
            return;
        };
        match agora_platform::write_private_durable(&store.with_file_name(self.file), &bytes) {
            Ok(()) => *held = Some(words),
            Err(e) => crate::log_line!("flow: {} could not be kept: {e}", self.file),
        }
    }
}
