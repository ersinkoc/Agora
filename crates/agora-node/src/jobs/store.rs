//! ADR-0197 section 2 (slice b3b, t-11275): what a node keeps of its jobs across its own restart, in `<data>/jobs/queue.json`. Only
//! what lets an agent be told once that its job ended with the node: the job's id, its agent and that agent's run, its class, its note
//! and when it was submitted and started. Never its command line or its variables (values an agent passed, a token among them, never
//! rest on disk); and a running job's first process, so the next node ends what a killed one's job left ([`super::left`]). A job that waited or ran when the node ended does not run again; it ends as [`super::Ended::NodeRestart`] and is told
//! once. A record leaves the file once its end has been told.

use std::ffi::OsStr;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Class, JobId, JobView};

/// The file's name below `<data>/jobs`.
pub const FILE: &str = "queue.json";
/// The most records the file holds (the most jobs a node has waiting and running, and room for those not yet told).
pub const MAX_RECORDS: usize = 256;

/// One job a node had not yet told the end of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// 32 lowercase hex characters.
    pub id: String,
    pub agent: String,
    /// 32 lowercase hex characters.
    pub first_run: String,
    pub class: String,
    pub exclusive: bool,
    pub note: String,
    pub submitted_ms: u64,
    pub started_ms: Option<u64>,
    /// Its first process while it runs (t-12903); `None` in a file from before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<super::left::First>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    version: u32,
    jobs: Vec<Record>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex16(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

fn class_name(c: Class) -> &'static str {
    match c {
        Class::Build => "build",
        Class::Test => "test",
        Class::Browser => "browser",
        Class::Bench => "bench",
    }
}

fn class_of(name: &str) -> Option<Class> {
    Some(match name {
        "build" => Class::Build,
        "test" => Class::Test,
        "browser" => Class::Browser,
        "bench" => Class::Bench,
        _ => return None,
    })
}

impl Record {
    /// The record of a job not yet ended; `None` for a job with no run (it is never kept: no agent can be told of it).
    pub fn of(view: &JobView) -> Option<Self> {
        Some(Self {
            id: hex(&view.id),
            agent: view.agent.as_str().to_owned(),
            first_run: hex(&view.first_run?),
            class: class_name(view.class).to_owned(),
            exclusive: view.exclusive,
            note: view.note.clone(),
            submitted_ms: view.submitted_ms,
            started_ms: view.started_ms,
            first: None,
        })
    }

    /// The job's view once the node that held it ended: ended as [`super::Ended::NodeRestart`] at `now_ms`. `None` for a record that
    /// cannot be read back whole (it is dropped, never guessed).
    pub fn ended(&self, now_ms: u64) -> Option<JobView> {
        let agent_ok = self
            .agent
            .strip_prefix("agent-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !agent_ok
            || self.note.len() > super::MAX_NOTE
            || agora_core::text::visible(&self.note) != self.note
        {
            return None;
        }
        Some(JobView {
            id: unhex16(&self.id)?,
            agent: agora_core::AgentId::new(self.agent.clone()),
            first_run: Some(unhex16(&self.first_run)?),
            class: class_of(&self.class)?,
            exclusive: self.exclusive,
            position: 0,
            waits_for: None,
            submitted_ms: self.submitted_ms,
            started_ms: self.started_ms,
            ended_ms: Some(now_ms),
            ended: Some(super::Ended::NodeRestart),
            memory_peak_bytes: None,
            cpu_ms: None,
            memory_cap_bytes: None,
            io_lowered: None,
            note: self.note.clone(),
            tail: None,
            log: None,
        })
    }
}

/// The records kept in `data`'s `jobs/queue.json`; none when there is no file or it cannot be read (a node never fails to start on it).
pub fn read(data: &Path) -> Vec<Record> {
    let Ok(root) = agora_platform::ConfinedDir::open_root(data) else {
        return Vec::new();
    };
    let Ok(dir) = root.subdir(OsStr::new("jobs"), false) else {
        return Vec::new();
    };
    let Ok(mut f) = dir.open_read(OsStr::new(FILE)) else {
        return Vec::new();
    };
    let mut text = String::new();
    if std::io::Read::read_to_string(&mut std::io::Read::take(&mut f, 1 << 20), &mut text).is_err()
    {
        return Vec::new();
    }
    serde_json::from_str::<File>(&text)
        .map(|f| f.jobs.into_iter().take(MAX_RECORDS).collect())
        .unwrap_or_default()
}

/// Writes `records` as `data`'s `jobs/queue.json`: a new file `0600` renamed over the old one, never through a link.
pub fn write(data: &Path, records: &[Record]) -> std::io::Result<()> {
    let root = agora_platform::ConfinedDir::open_root(data)?;
    let dir = root.subdir(OsStr::new("jobs"), true)?;
    let body = serde_json::to_vec(&File {
        version: 1,
        jobs: records.iter().take(MAX_RECORDS).cloned().collect(),
    })
    .map_err(std::io::Error::other)?;
    let tmp = format!("{FILE}.{}.tmp", std::process::id());
    let _ = dir.remove_file(OsStr::new(&tmp));
    let mut f = dir.create_new(OsStr::new(&tmp), 0o600)?;
    std::io::Write::write_all(&mut f, &body)?;
    f.sync_all()?;
    dir.rename_over(&f, OsStr::new(&tmp), OsStr::new(FILE))?;
    dir.sync()
}

/// How long a job's log is kept.
pub const LOG_KEPT: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// The most all jobs' logs on a node may take together; the oldest go first beyond it.
pub const LOGS_BUDGET: u64 = 1 << 30;

/// Sweeps `data`'s `jobs/<agent-N>/<id>.log`: each older than [`LOG_KEPT`] goes, then the oldest until all take at most
/// [`LOGS_BUDGET`]; never the log of a job in `running`. Only files named as logs, in folders named as agents', are looked at; a link is
/// removed as a link, never followed. A name is looked at and then removed, so one swapped for a link in between is removed as it
/// is; whoever can do that in the node's own data folder is the node's own user already. How many went. `aged`: the clock may be trusted
/// for a log's age ([`crate::steady_clock`]); without it only the budget counts.
pub fn sweep_logs(data: &Path, running: &[JobId], now: std::time::SystemTime, aged: bool) -> usize {
    sweep_logs_within(data, running, now, aged, LOGS_BUDGET)
}

fn sweep_logs_within(
    data: &Path,
    running: &[JobId],
    now: std::time::SystemTime,
    aged: bool,
    budget: u64,
) -> usize {
    let keep: Vec<String> = running
        .iter()
        .map(|id| format!("{}.log", hex(id)))
        .collect();
    let agent_dir = |name: &str| {
        name.strip_prefix("agent-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let log_name = |name: &str| {
        name.strip_suffix(".log").is_some_and(|h| {
            h.len() == 32 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        })
    };
    let Ok(agents) = std::fs::read_dir(data.join("jobs")) else {
        return 0;
    };
    let mut logs: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for a in agents.filter_map(Result::ok).take(4096) {
        let name = a.file_name().to_string_lossy().into_owned();
        let is_dir = std::fs::symlink_metadata(a.path()).is_ok_and(|m| m.file_type().is_dir());
        if !agent_dir(&name) || !is_dir {
            continue;
        }
        let Ok(files) = std::fs::read_dir(a.path()) else {
            continue;
        };
        for f in files.filter_map(Result::ok).take(4096) {
            let name = f.file_name().to_string_lossy().into_owned();
            let Ok(m) = std::fs::symlink_metadata(f.path()) else {
                continue;
            };
            if !log_name(&name) || keep.contains(&name) || m.file_type().is_dir() {
                continue;
            }
            logs.push((m.modified().unwrap_or(now), m.len(), f.path()));
        }
    }
    let mut gone = 0;
    logs.sort();
    let mut kept: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for (at, len, path) in logs {
        let old = aged && now.duration_since(at).is_ok_and(|age| age > LOG_KEPT);
        if old && std::fs::remove_file(&path).is_ok() {
            gone += 1;
        } else if !old {
            kept.push((at, len, path));
        }
    }
    let mut total: u64 = kept.iter().map(|(_, len, _)| len).sum();
    for (_, len, path) in kept {
        if total <= budget {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            gone += 1;
        }
    }
    gone
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn view(id: u8) -> JobView {
        JobView {
            id: [id; 16],
            agent: agora_core::AgentId::new("agent-4"),
            first_run: Some([9; 16]),
            class: Class::Build,
            exclusive: true,
            position: 1,
            waits_for: None,
            submitted_ms: 5,
            started_ms: Some(6),
            ended_ms: None,
            ended: None,
            memory_peak_bytes: None,
            cpu_ms: None,
            memory_cap_bytes: None,
            io_lowered: None,
            note: "a build".into(),
            tail: None,
            log: None,
        }
    }

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-jobstore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A record comes back as the job ended with its node, and holds nothing of its command or its variables.
    #[test]
    fn a_record_comes_back_ended_and_holds_no_command() {
        let d = dir("back");
        let r = Record::of(&view(1)).unwrap();
        write(&d, std::slice::from_ref(&r)).unwrap();
        let text = std::fs::read_to_string(d.join("jobs").join(FILE)).unwrap();
        assert!(!text.contains("argv") && !text.contains("env"), "{text}");
        let back = read(&d);
        assert_eq!(back, [r]);
        let v = back[0].ended(77).unwrap();
        assert_eq!(
            (v.id, v.ended, v.ended_ms, v.started_ms),
            (
                [1; 16],
                Some(super::super::Ended::NodeRestart),
                Some(77),
                Some(6)
            )
        );
        assert_eq!(v.first_run, Some([9; 16]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join("jobs").join(FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A job with no run is never kept; a record that cannot be read back whole is dropped, never guessed; a file that cannot be read
    /// is no records.
    #[test]
    fn what_cannot_be_read_whole_is_dropped() {
        let mut v = view(2);
        v.first_run = None;
        assert!(Record::of(&v).is_none());
        let good = Record::of(&view(3)).unwrap();
        for bad in [
            Record {
                id: "zz".into(),
                ..good.clone()
            },
            Record {
                agent: "../x".into(),
                ..good.clone()
            },
            Record {
                class: "rm".into(),
                ..good.clone()
            },
            Record {
                first_run: "ab".into(),
                ..good.clone()
            },
            Record {
                note: "a\u{7}".into(),
                ..good.clone()
            },
        ] {
            assert!(bad.ended(1).is_none(), "{bad:?}");
        }
        let d = dir("bad");
        assert!(read(&d).is_empty());
        std::fs::create_dir_all(d.join("jobs")).unwrap();
        std::fs::write(d.join("jobs").join(FILE), b"{not json").unwrap();
        assert!(read(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Logs older than a day go, then the oldest beyond the budget; a running job's log, another file and what a link points at stay.
    #[cfg(unix)]
    #[test]
    fn logs_are_swept_by_age_then_by_budget_never_a_running_jobs() {
        let d = dir("sweep");
        let agent = d.join("jobs").join("agent-1");
        std::fs::create_dir_all(&agent).unwrap();
        let now = std::time::SystemTime::now();
        let put = |id: u8, bytes: usize, age_s: u64| {
            let p = agent.join(format!("{}.log", hex(&[id; 16])));
            std::fs::write(&p, vec![b'x'; bytes]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(age_s))
                .unwrap();
            p
        };
        let old = put(1, 10, 25 * 3600);
        let running_old = put(2, 10, 25 * 3600);
        let oldest = put(3, 600, 300);
        let newer = put(4, 600, 200);
        let newest = put(5, 600, 100);
        std::fs::write(agent.join("notes.txt"), b"x").unwrap();
        let outside = d.join("outside.log");
        std::fs::write(&outside, b"keep").unwrap();
        std::os::unix::fs::symlink(&outside, agent.join(format!("{}.log", hex(&[6; 16])))).unwrap();
        // One look at the clock removes nothing for its age (F517953).
        assert_eq!(sweep_logs_within(&d, &[[2; 16]], now, false, 1 << 20), 0);
        let gone = sweep_logs_within(&d, &[[2; 16]], now, true, 1300);
        assert!(
            !old.exists() && running_old.exists(),
            "a day old goes, a running job's stays"
        );
        assert!(
            !oldest.exists() && newer.exists() && newest.exists(),
            "the oldest beyond the budget goes"
        );
        assert!(agent.join("notes.txt").exists());
        assert_eq!(
            std::fs::read(&outside).unwrap(),
            b"keep",
            "a link is never followed"
        );
        assert!(gone >= 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The file is written new and renamed over the old one: never through a link put in its place.
    #[cfg(unix)]
    #[test]
    fn the_file_is_never_written_through_a_link() {
        let d = dir("link");
        std::fs::create_dir_all(d.join("jobs")).unwrap();
        let elsewhere = d.join("elsewhere");
        std::fs::write(&elsewhere, b"keep").unwrap();
        std::os::unix::fs::symlink(&elsewhere, d.join("jobs").join(FILE)).unwrap();
        write(&d, &[Record::of(&view(4)).unwrap()]).unwrap();
        assert_eq!(std::fs::read(&elsewhere).unwrap(), b"keep");
        assert!(!std::fs::symlink_metadata(d.join("jobs").join(FILE))
            .unwrap()
            .file_type()
            .is_symlink());
        let _ = std::fs::remove_dir_all(&d);
    }
}
