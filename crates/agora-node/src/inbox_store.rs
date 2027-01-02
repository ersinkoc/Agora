//! The node's durable copy of each agent run's ordinary mesh inbox (ADR-0079: an agent the holder keeps across a node restart keeps
//! its unread messages; the follow-up "A mesh message to another machine's agent lost around that node's restart", 2026-12-03). The
//! broker's inbox ring lives in memory; this store writes what enters it to `<data>/inboxes/<run id in hex>`, off the broker's lock
//! (the mesh server's writer thread copies the new items under the lock and writes after it), and gives it back when the run is taken
//! up again.
//!
//! A file is the 8-byte header [`MAGIC`] (its last byte the format version) and then records, each a 4-byte big-endian length and that
//! many bytes of JSON. Reading stops at the first record that is not whole or does not parse (a short tail after a kill, a corrupt
//! byte), and a file with another header reads as empty: what is past the last good record is nothing, never a panic. A file is
//! appended to until it holds twice the ring's count ([`agora_mesh::broker::Limits::inbox_capacity`]) or [`MAX_BYTES`]; then it is
//! written again with the ring's newest count and at most half of [`MAX_BYTES`], through a temporary file and a rename
//! (`agora_platform::write_private`, owner-only), never cut in place. So a busy run's file is written again about once per
//! `inbox_capacity` new items, not on every one. Restoring keeps the ring's newest count. It is removed when its run ends, and at
//! start-up when no run taken up is its own.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use agora_core::AgentId;
use agora_mesh::broker::{
    counts_as_unread, doubt_of_mark_alone, is_unread_kind, Above, BroadcastMark, Message,
    Provenance, RemoteId, TaskAcceptance, INBOX_KINDS,
};
use serde_json::{json, Value};

/// The header of an inbox file: `AGINBOX` and the format version.
pub(crate) const MAGIC: &[u8; 8] = b"AGINBOX\x01";
/// The most bytes an inbox file holds; written again, it keeps at most half of it (the newest items that fit), so appends follow.
pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;
/// A record longer than this is not one (a corrupt length): reading stops there.
const MAX_RECORD: usize = 4 * 1024 * 1024;

/// A run id as its file is named: 32 lowercase hex digits.
fn hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

/// The number of a broker message id (`m-<number>`).
fn number(id: &str) -> Option<u64> {
    id.strip_prefix("m-")?.parse().ok()
}

/// The kind an item was filed under. One this program does not know (a newer version wrote the file, and the machine went back) reads as a
/// plain message from the same sender: an item is never lost, nor what stands behind it, for a word.
fn kind(word: &str) -> &'static str {
    INBOX_KINDS
        .into_iter()
        .find(|k| *k == word)
        .unwrap_or("message")
}

pub(crate) fn encode(m: &Message) -> Vec<u8> {
    let mut v = json!({
        "id": m.id,
        "from": m.provenance.from.as_str(),
        "from_kind": m.provenance.kind,
        "node": m.provenance.node,
        "project": m.provenance.project,
        "to": m.to,
        "body": m.body,
        "refs": m.refs,
        "at_ms": m.at_ms,
        "reply_to": m.reply_to,
        "kind": m.kind,
        "task_acceptance": m.task_acceptance.as_ref().map(|t| json!({
            "project_id": t.project_id, "task_id": t.task_id,
            "report_revision": t.report_revision, "accepted_at_ms": t.accepted_at_ms,
        })),
        "remote": m.remote.as_ref().map(|r| json!({"node": r.node, "id": r.id})),
    });
    // t-3741: a person's display name, only on a person's message: every other item is written as before it.
    if !m.provenance.name.is_empty() {
        v["from_name"] = json!(m.provenance.name);
    }
    // ADR-0147 Amendment B: the hub's post id, only on a copy of a channel post: every other item is written as before it.
    if let Some(post_id) = &m.post_id {
        v["post_id"] = json!(post_id);
    }
    // ADR-0192: a copy of a message to every agent keeps its mark, so a run taken up again still counts one that asked to wake.
    if let Some(b) = &m.broadcast {
        v["broadcast"] = json!({"id": b.id, "wake": b.wake});
    }
    let body = v.to_string().into_bytes();
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

fn decode(bytes: &[u8]) -> Option<Message> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let s = |k: &str| v.get(k)?.as_str().map(str::to_string);
    let id = s("id")?;
    number(&id)?;
    let task_acceptance = match v.get("task_acceptance") {
        Some(Value::Null) | None => None,
        Some(t) => Some(Box::new(TaskAcceptance {
            project_id: t.get("project_id")?.as_str()?.to_string(),
            task_id: t.get("task_id")?.as_str()?.to_string(),
            report_revision: t.get("report_revision")?.as_u64()?,
            accepted_at_ms: t.get("accepted_at_ms")?.as_u64()?,
        })),
    };
    let remote = match v.get("remote") {
        Some(Value::Null) | None => None,
        Some(r) => Some(Box::new(RemoteId {
            node: r.get("node")?.as_str()?.to_string(),
            id: r.get("id")?.as_str()?.to_string(),
        })),
    };
    Some(Message {
        id,
        provenance: Provenance {
            from: AgentId::new(s("from")?),
            kind: s("from_kind")?,
            node: s("node")?,
            project: s("project")?,
            name: match v.get("from_name") {
                Some(Value::Null) | None => String::new(),
                Some(n) => n.as_str()?.to_string(),
            },
        },
        to: s("to")?,
        body: s("body")?,
        refs: v
            .get("refs")?
            .as_array()?
            .iter()
            .map(|r| r.as_str().map(str::to_string))
            .collect::<Option<_>>()?,
        at_ms: v.get("at_ms")?.as_u64()?,
        reply_to: match v.get("reply_to") {
            Some(Value::Null) | None => None,
            Some(r) => Some(r.as_str()?.to_string()),
        },
        kind: kind(v.get("kind")?.as_str()?),
        task_acceptance,
        remote,
        // ADR-0147 Amendment B: kept only when it is a post id (32 lowercase hex characters); any other value is dropped, not refused.
        post_id: v
            .get("post_id")
            .and_then(Value::as_str)
            .filter(|p| agora_protocol::is_post_id(p))
            .map(str::to_string),
        // ADR-0192: a mark that is not one (no id or one the hub does not write, or a wake that is not a boolean) is dropped, the
        // record kept, as for `post_id`.
        broadcast: v.get("broadcast").and_then(|b| {
            Some(Box::new(BroadcastMark {
                id: b
                    .get("id")?
                    .as_str()
                    .filter(|id| agora_protocol::is_post_id(id))?
                    .to_string(),
                wake: b.get("wake")?.as_bool()?,
            }))
        }),
    })
}

/// The records of an inbox file's bytes, up to the last good one, with the length of the whole part read; nothing for another header.
pub(crate) fn read_records(bytes: &[u8]) -> (Vec<Message>, usize) {
    let Some(mut rest) = bytes.strip_prefix(MAGIC.as_slice()) else {
        return (Vec::new(), 0);
    };
    let mut out = Vec::new();
    let mut good = MAGIC.len();
    while rest.len() >= 4 {
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if len > MAX_RECORD || rest.len() < 4 + len {
            break;
        }
        let Some(m) = decode(&rest[4..4 + len]) else {
            break;
        };
        out.push(m);
        good += 4 + len;
        rest = &rest[4 + len..];
    }
    (out, good)
}

/// What the store knows of an agent's run.
struct Bound {
    run: [u8; 16],
    /// The highest message number written for it.
    last: u64,
    count: usize,
    bytes: usize,
    /// Over a bound after the last append: the next pass writes the file again from the whole ring.
    rewrite: bool,
    /// ADR-0147: the read mark written to its mark file (`None`: none yet, so the first is written, 0 included: a run with no mark file
    /// is only one kept by a node from before read marks).
    mark: Option<u64>,
    /// The inbox file, or the mark file, could not be read: neither is written over until it was read.
    unread: bool,
    unread_mark: bool,
    /// t-15593: what its [`ABOVE_SUFFIX`] file holds, `Some(None)` without one. `None`: it could not be read, and is not written over
    /// until it was.
    above: Option<Option<Above>>,
    /// ADR-0211: the kept runs this run took its inbox from ([`InboxStore::adopt`]); their files go once this run's whole file is written.
    adopted: Vec<[u8; 16]>,
}

impl Bound {
    /// Notes what the run's inbox file holds (`bytes`) and gives its records.
    fn take(&mut self, bytes: &[u8]) -> Vec<Message> {
        let (records, good) = read_records(bytes);
        self.last = records
            .iter()
            .filter_map(|m| number(&m.id))
            .max()
            .unwrap_or(0);
        self.count = records.len();
        self.bytes = good;
        // No file, one that was not whole, or one with another header is written again (never appended after a broken tail). A whole
        // file with no message in it stays: each write waits for the disk twice, at every start for every agent (t-13860).
        self.rewrite = good == 0 || good != bytes.len();
        self.unread = false;
        records
    }
}

/// What a run's files give back when it is bound ([`InboxStore::bind`]).
pub(crate) struct Restored {
    pub messages: Vec<Message>,
    /// ADR-0147: the read mark kept with the run, `None` when it has no mark file.
    pub mark: Option<u64>,
    /// t-15593: what was kept beside the mark. `None`: nothing was, so a node from before it kept the mark alone (t-15601).
    pub above: Option<Above>,
    /// F518769: the run had a file here (or one that cannot be read), so an earlier start of the node had it in the mesh. A run's file
    /// is written within a pass of its start, also for an empty inbox.
    pub known: bool,
}

/// ADR-0147: the suffix of a run's read-mark file beside its inbox file (`<run id in hex>.read`, the number in decimal).
const MARK_SUFFIX: &str = ".read";

/// t-15593: the suffix of the file beside it with what the run read above the mark. A file of its own, as a node from before it reads the
/// mark file as one number. Every run has one, also with nothing in it: a run without one was last kept by such a node (t-15601).
const ABOVE_SUFFIX: &str = ".read-also";

/// The text of a run's [`ABOVE_SUFFIX`] file: the run, how many numbers follow and up to where its items are in doubt, then one number a
/// line.
fn above_text(run: &str, above: &Above) -> String {
    let mut text = format!("{run} {} {}\n", above.also.len(), above.doubt);
    for n in &above.also {
        text.push_str(&format!("{n}\n"));
    }
    text
}

/// What such a text says. `None` for one that is torn, of another run or not ours: too few numbers show an item once more, a wrong one
/// would hide it.
fn above_of(run: &str, text: &str) -> Option<Above> {
    let mut lines = text.strip_suffix('\n')?.split('\n');
    let (count, doubt) = lines
        .next()?
        .strip_prefix(run)?
        .strip_prefix(' ')?
        .split_once(' ')?;
    let also: BTreeSet<u64> = lines.map(|l| l.parse().ok()).collect::<Option<_>>()?;
    let doubt = doubt.parse().ok()?;
    (count.parse() == Ok(also.len())).then_some(Above { also, doubt })
}

/// What the writer thread asks the broker for an agent: the items above `after`, or the whole ring when `whole`.
pub(crate) struct Want {
    pub agent: AgentId,
    pub after: u64,
    pub whole: bool,
}

pub(crate) struct InboxStore {
    /// ADR-0211: agents whose adopted kept run's files went, with that run, for the mesh server to take off its kept list.
    adopted_done: Vec<(AgentId, [u8; 16])>,
    dir: PathBuf,
    capacity: usize,
    bound: HashMap<AgentId, Bound>,
}

impl InboxStore {
    /// Opens (making it, owner-only) the folder; returns the store and the highest message number its files hold (0 when none), which
    /// the broker's ids must stay above.
    pub(crate) fn open(dir: &Path, capacity: usize) -> io::Result<(Self, u64)> {
        agora_platform::ensure_private_dir(dir)?;
        let mut highest = 0;
        for entry in std::fs::read_dir(dir)?.flatten() {
            if run_of(&entry.path()).is_some() {
                // A file that cannot be read gives no number, and needs none: `sessions/mesh-ids` is what keeps new numbers above the
                // old ones (`mesh_server::reserve_ids`: the end of the last range, on disk before any of it is handed out; while that
                // file cannot be read no number is handed out at all). This one is the second line, for a lost `mesh-ids`.
                let bytes = std::fs::read(entry.path()).unwrap_or_default();
                let (records, _) = read_records(&bytes);
                if let Some(n) = records.iter().filter_map(|m| number(&m.id)).max() {
                    highest = highest.max(n);
                }
            }
        }
        Ok((
            Self {
                dir: dir.to_path_buf(),
                capacity: capacity.max(1),
                bound: HashMap::new(),
                adopted_done: Vec::new(),
            },
            highest,
        ))
    }

    fn path(&self, run: &[u8; 16]) -> PathBuf {
        self.dir.join(hex(run))
    }

    fn mark_path(&self, run: &[u8; 16]) -> PathBuf {
        self.dir.join(format!("{}{MARK_SUFFIX}", hex(run)))
    }

    fn above_path(&self, run: &str) -> PathBuf {
        self.dir.join(format!("{run}{ABOVE_SUFFIX}"))
    }

    /// t-15593: what the run named `run` read above its mark, or the error of a file that cannot be read. `None` without a file, which
    /// says that an older node kept the run (t-15601). One that is there and torn, or not this run's, says nothing: an item is shown
    /// once more, never hidden.
    fn above_in(&self, run: &str) -> io::Result<Option<Above>> {
        let text = crate::if_there::text(&self.above_path(run))?;
        Ok(text.map(|t| above_of(run, &t).unwrap_or_default()))
    }

    /// `agent` runs as `run` now: what its file holds, to put back in its inbox (`None` when it already ran as `run`: nothing changes).
    /// A run with no file starts one from the whole ring at the next pass (a restart of a process that died keeps its inbox).
    pub(crate) fn bind(&mut self, agent: &AgentId, run: [u8; 16]) -> Option<Restored> {
        if self.bound.get(agent).is_some_and(|b| b.run == run) {
            return None;
        }
        // ADR-0147: a mark file that does not hold a number is none.
        let mark_text = crate::if_there::text(&self.mark_path(&run));
        let unread_mark = mark_text.is_err();
        let mark = mark_text
            .ok()
            .flatten()
            .and_then(|t| t.trim().parse::<u64>().ok());
        let above = self.above_in(&hex(&run)).ok();
        let read = crate::if_there::bytes(&self.path(&run));
        if let Err(e) = &read {
            crate::log_line!(
                "mesh: the inbox kept for {} cannot be read ({e}); it is left as it is",
                agent.as_str()
            );
        }
        let mut bound = Bound {
            run,
            last: 0,
            count: 0,
            bytes: 0,
            rewrite: false,
            mark,
            unread: true,
            unread_mark,
            above: above.clone(),
            adopted: Vec::new(),
        };
        let known = !matches!(read, Ok(None));
        let records = match read {
            Ok(bytes) => bound.take(&bytes.unwrap_or_default()),
            Err(_) => Vec::new(),
        };
        self.bound.insert(agent.clone(), bound);
        Some(Restored {
            messages: records,
            // A mark that cannot be read says nothing was read: a notice too many, never a message taken as read.
            mark: if unread_mark { Some(0) } else { mark },
            // One that cannot be read now is given back later ([`Self::write_above`]): it is no older node's run.
            above: above.unwrap_or_else(|| Some(Above::default())),
            known,
        })
    }

    /// F518769: whether an earlier start of the node had `run` in the mesh ([`Restored::known`]).
    pub(crate) fn knows(&self, run: &[u8; 16]) -> bool {
        self.path(run).exists()
    }

    /// ADR-0211: `agent`, bound to `run` (the run of the resume that continues its conversation), takes its inbox from the files of
    /// `kept`, the runs a start kept for it, and the lowest of their read marks (a mark too low shows an item once more; one too high would
    /// hide it). `None` (nothing changes) when `agent` is not bound to `run` (another launch took its place), or when a kept file cannot be
    /// read (they stay kept). The next pass writes this run's whole file; only then do `kept`'s files go ([`Self::take_adopted_done`]), so
    /// a crash in between gives the items again at worst, never loses them.
    pub(crate) fn adopt(
        &mut self,
        agent: &AgentId,
        run: [u8; 16],
        kept: &[[u8; 16]],
    ) -> Option<Restored> {
        if self.bound.get(agent).is_none_or(|b| b.run != run)
            || kept.is_empty()
            || kept.contains(&run)
        {
            return None;
        }
        let mut by_number: std::collections::BTreeMap<u64, Message> =
            std::collections::BTreeMap::new();
        let mut lowest: Option<u64> = None;
        let mut read = Vec::new();
        for from in kept {
            let bytes = match crate::if_there::bytes(&self.path(from)) {
                Ok(bytes) => bytes.unwrap_or_default(),
                Err(e) => {
                    crate::log_line!(
                        "mesh: the inbox kept for {} cannot be read ({e}); it stays kept",
                        agent.as_str()
                    );
                    return None;
                }
            };
            let (messages, _) = read_records(&bytes);
            // As in `bind`: a mark that cannot be read says nothing was read; a file with none (from before read marks) was all read.
            let mark = match crate::if_there::text(&self.mark_path(from)) {
                Err(_) => 0,
                Ok(text) => text
                    .and_then(|t| t.trim().parse::<u64>().ok())
                    .unwrap_or_else(|| {
                        messages
                            .iter()
                            .filter_map(|m| number(&m.id))
                            .max()
                            .unwrap_or(0)
                    }),
            };
            lowest = Some(lowest.map_or(mark, |l| l.min(mark)));
            read.push((
                mark,
                self.above_in(&hex(from))
                    .unwrap_or_else(|_| Some(Above::default())),
            ));
            for m in messages {
                if let Some(n) = number(&m.id) {
                    by_number.insert(n, m);
                }
            }
        }
        // t-15593: above the lowest mark, what each of them had read. When one was kept by an older node, that is not known.
        let above = read
            .into_iter()
            .map(|(mark, above)| Some((mark, above?)))
            .collect::<Option<Vec<_>>>()
            .map(|read| Above {
                also: by_number
                    .keys()
                    .copied()
                    .filter(|n| lowest.is_some_and(|l| *n > l))
                    .filter(|n| read.iter().all(|(mark, a)| n <= mark || a.also.contains(n)))
                    .collect(),
                doubt: read.iter().map(|(_, a)| a.doubt).max().unwrap_or(0),
            });
        let b = self.bound.get_mut(agent)?;
        b.adopted = kept.to_vec();
        b.rewrite = true;
        Some(Restored {
            messages: by_number.into_values().collect(),
            mark: lowest,
            above,
            known: true,
        })
    }

    /// ADR-0211: the agents whose adopted kept runs' files went since the last call, with those runs.
    pub(crate) fn take_adopted_done(&mut self) -> Vec<(AgentId, [u8; 16])> {
        std::mem::take(&mut self.adopted_done)
    }

    /// ADR-0211: the kept runs `agent`'s bound run is taking its inbox from, until its own whole file is written.
    pub(crate) fn adopting(&self, agent: &AgentId) -> &[[u8; 16]] {
        self.bound.get(agent).map_or(&[], |b| b.adopted.as_slice())
    }

    /// ADR-0211: the items of `run`'s file its agent `agent` never read (as [`Self::unread_of_swept`] counts them). The items in doubt
    /// above a mark an older node kept alone are judged from the items that count as unread for `agent`, never its own, as the broker
    /// judges them when it takes the run up (`Mesh::restore_mark_alone`, t-15601).
    pub(crate) fn unread_of_run(&self, run: &[u8; 16], agent: &AgentId) -> Vec<Message> {
        self.unread_in(&hex(run), Some(agent))
    }

    /// ADR-0211: whether `run`'s file can be read now (one that is not there reads as empty).
    pub(crate) fn readable(&self, run: &[u8; 16]) -> bool {
        crate::if_there::bytes(&self.path(run)).is_ok()
    }

    /// ADR-0211: `run`'s files go (a kept run that was dropped).
    pub(crate) fn remove_run(&self, run: &[u8; 16]) {
        let _ = std::fs::remove_file(self.path(run));
        let _ = std::fs::remove_file(self.mark_path(run));
        let _ = std::fs::remove_file(self.above_path(&hex(run)));
    }

    #[cfg(test)]
    pub(crate) fn is_bound_for_test(&self, agent: &AgentId) -> bool {
        self.bound.contains_key(agent)
    }

    /// `agent`'s run ended: its files go.
    pub(crate) fn unbind(&mut self, agent: &AgentId) {
        if let Some(b) = self.bound.remove(agent) {
            let _ = std::fs::remove_file(self.path(&b.run));
            let _ = std::fs::remove_file(self.mark_path(&b.run));
            let _ = std::fs::remove_file(self.above_path(&hex(&b.run)));
        }
    }

    /// ADR-0147: writes each bound run's read mark that moved since it was last written (a small file of its own, owner-only, through
    /// a temporary file and a rename), and the first one of a run whatever it is (0 for an agent that read nothing yet). A failed write
    /// is tried again at the next pass.
    ///
    /// Returns the marks of files that can be read again ([`Self::bind`] could not): the broker's to take.
    pub(crate) fn write_marks(&mut self, marks: Vec<(AgentId, u64)>) -> Vec<(AgentId, u64)> {
        let mut back = Vec::new();
        for (agent, n) in marks {
            let Some(bound) = self.bound.get(&agent) else {
                continue;
            };
            // Most passes have no new mark. Recover an unread mark even when the number looks current.
            if !bound.unread_mark && bound.mark.is_some_and(|written| n <= written) {
                continue;
            }
            let path = self.mark_path(&bound.run);
            let Some(b) = self.bound.get_mut(&agent) else {
                continue;
            };
            if b.unread_mark {
                let Ok(text) = crate::if_there::text(&path) else {
                    continue;
                };
                b.mark = text.and_then(|t| t.trim().parse::<u64>().ok());
                b.unread_mark = false;
                back.extend(b.mark.map(|m| (agent.clone(), m)));
            }
            if b.mark.is_some_and(|written| n <= written) {
                continue;
            }
            if agora_platform::write_private(&path, n.to_string().as_bytes()).is_ok() {
                b.mark = Some(n);
            }
        }
        back
    }

    /// t-15593: writes what each bound run read above its mark, when that changed or it has no file yet. A failed write is tried again at
    /// the next pass. A crash at a run's first pass, after its mark and before this file, leaves it as an older node's: told, not lost
    /// (t-15601). Returns, as [`Self::write_marks`] does, what files hold that can be read again; they are written at the pass after,
    /// with the broker's.
    pub(crate) fn write_above(&mut self, above: Vec<(AgentId, Above)>) -> Vec<(AgentId, Above)> {
        let mut back = Vec::new();
        for (agent, now) in above {
            let Some(b) = self.bound.get(&agent) else {
                continue;
            };
            let run = hex(&b.run);
            let written = match &b.above {
                Some(written) if written.as_ref() == Some(&now) => continue,
                Some(_) => {
                    let text = above_text(&run, &now);
                    if agora_platform::write_private(&self.above_path(&run), text.as_bytes())
                        .is_err()
                    {
                        continue;
                    }
                    Some(now)
                }
                None => {
                    let Ok(held) = self.above_in(&run) else {
                        continue;
                    };
                    back.extend(held.clone().map(|h| (agent.clone(), h)));
                    held
                }
            };
            if let Some(b) = self.bound.get_mut(&agent) {
                b.above = Some(written);
            }
        }
        back
    }

    /// Whether any bound run owes a rewrite after a failed or bounded write (t-16690 v3).
    pub(crate) fn owes(&self) -> bool {
        self.bound.values().any(|b| b.rewrite)
    }

    /// What the writer thread asks the broker for, for each run bound.
    pub(crate) fn wants(&self) -> Vec<Want> {
        self.bound
            .iter()
            .map(|(agent, b)| Want {
                agent: agent.clone(),
                after: b.last,
                whole: b.rewrite,
            })
            .collect()
    }

    /// Writes what the broker gave for each [`Want`]: appended, or the whole file again for a `whole` one or one past a bound. Returns
    /// what files hold that can be read again ([`Self::bind`] could not): the caller puts it back in the broker before the next pass,
    /// which writes what came meanwhile.
    pub(crate) fn write(&mut self, got: Vec<(Want, Vec<Message>)>) -> Vec<(AgentId, Vec<Message>)> {
        let mut back = Vec::new();
        for (want, messages) in got {
            let Some(b) = self.bound.get(&want.agent) else {
                continue;
            };
            // Delay formatting the run id and joining the path until there is file work.
            if b.unread {
                let path = self.path(&b.run);
                let Some(b) = self.bound.get_mut(&want.agent) else {
                    continue;
                };
                if let Ok(bytes) = crate::if_there::bytes(&path) {
                    let bytes = bytes.unwrap_or_default();
                    let records = b.take(&bytes);
                    crate::log_line!(
                        "mesh: the inbox kept for {} can be read again: {} messages put back",
                        want.agent.as_str(),
                        records.len()
                    );
                    back.push((want.agent, records));
                }
                continue;
            }
            let records: Vec<(u64, Vec<u8>)> = messages
                .iter()
                .filter_map(|m| Some((number(&m.id)?, encode(m))))
                .collect();
            // Headroom (agent-113's review of ff1715987): appended until twice the ring's count or the byte cap, so a full ring
            // does not have its file written again on every new item.
            let over = b.count + records.len() > 2 * self.capacity
                || b.bytes + records.iter().map(|(_, r)| r.len()).sum::<usize>() > MAX_BYTES;
            if want.whole {
                self.rewrite(&want.agent, &self.path(&b.run), records);
            } else if over {
                // Appending would pass a bound: the next pass asks for the whole ring and writes the file again.
                if let Some(b) = self.bound.get_mut(&want.agent) {
                    b.rewrite = true;
                }
            } else if !records.is_empty() {
                self.append(&want.agent, &self.path(&b.run), records);
            }
        }
        back
    }

    fn append(&mut self, agent: &AgentId, path: &Path, records: Vec<(u64, Vec<u8>)>) {
        let added: usize = records.iter().map(|(_, r)| r.len()).sum();
        let last = records.last().map_or(0, |(n, _)| *n);
        let mut buf = Vec::with_capacity(added);
        for (_, r) in &records {
            buf.extend_from_slice(r);
        }
        let written = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .and_then(|mut f| f.write_all(&buf));
        let Some(b) = self.bound.get_mut(agent) else {
            return;
        };
        match written {
            Ok(()) => {
                b.last = b.last.max(last);
                b.count += records.len();
                b.bytes += added;
            }
            // No file (removed under it) or a failed write: written again whole at the next pass.
            Err(_) => b.rewrite = true,
        }
    }

    /// Writes the file again with the newest of `records`: the ring's count and at most half the byte cap, through a temporary file and
    /// a rename.
    fn rewrite(&mut self, agent: &AgentId, path: &Path, records: Vec<(u64, Vec<u8>)>) {
        let mut kept: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut size = MAGIC.len();
        for (n, r) in records.into_iter().rev() {
            if kept.len() >= self.capacity || size + r.len() > MAX_BYTES / 2 {
                break;
            }
            size += r.len();
            kept.push((n, r));
        }
        kept.reverse();
        let mut buf = Vec::with_capacity(size);
        buf.extend_from_slice(MAGIC);
        for (_, r) in &kept {
            buf.extend_from_slice(r);
        }
        let written = agora_platform::write_private(path, &buf);
        let Some(b) = self.bound.get_mut(agent) else {
            return;
        };
        if written.is_ok() {
            b.last = b.last.max(kept.last().map_or(0, |(n, _)| *n));
            b.count = kept.len();
            b.bytes = size;
            b.rewrite = false;
            // ADR-0211: this run's whole file holds what it adopted now: the kept run's files go.
            for from in std::mem::take(&mut b.adopted) {
                let _ = std::fs::remove_file(self.dir.join(hex(&from)));
                for suffix in [MARK_SUFFIX, ABOVE_SUFFIX] {
                    let _ = std::fs::remove_file(self.dir.join(format!("{}{suffix}", hex(&from))));
                }
                self.adopted_done.push((agent.clone(), from));
            }
        }
    }

    /// At start-up, after the holder's agents were taken up: every file (and temporary file left by a write) of a run that is not
    /// bound and not in `spare` goes.
    pub(crate) fn sweep(&self, spare: &[[u8; 16]]) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let keep = self.keeps(spare);
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // ADR-0147: a run's mark files go with its inbox file.
            let run = name
                .strip_suffix(MARK_SUFFIX)
                .or_else(|| name.strip_suffix(ABOVE_SUFFIX))
                .unwrap_or(&name);
            let ours = run_of(Path::new(run)).is_some() || name.contains(".tmp-");
            if ours && !keep.iter().any(|k| k == run) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

impl InboxStore {
    /// The runs whose files [`Self::sweep`] keeps: the bound ones and `spare`.
    fn keeps(&self, spare: &[[u8; 16]]) -> Vec<String> {
        self.bound
            .values()
            .map(|b| &b.run)
            .chain(spare)
            .map(hex)
            .collect()
    }

    /// t-13886: what [`Self::sweep`] removes and its agent never read: from each run file it removes, the items above the run's read
    /// mark (every item when the mark cannot be read; none when the run has no mark file, whose items a node before ADR-0147 left and
    /// which are taken as read). A file that cannot be read gives nothing.
    pub(crate) fn unread_of_swept(&self, spare: &[[u8; 16]]) -> Vec<Message> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let keep = self.keeps(spare);
        let mut unread = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if run_of(&entry.path()).is_none() || keep.contains(&name) {
                continue;
            }
            unread.extend(self.unread_in(&name, None));
        }
        unread
    }

    /// The runs that have a file here.
    pub(crate) fn runs(&self) -> Vec<[u8; 16]> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|e| run_of(&e.path()))
            .filter_map(|name| crate::ledger::hex_run(&name))
            .collect()
    }

    /// The unread items of the run file `name` (see [`Self::unread_of_swept`]). `agent`, when the caller knows whose run it is, is the
    /// run's: its own items then do not count toward the ones in doubt of a mark kept alone ([`Self::unread_of_run`]). A file the
    /// sweep goes to tell of has no agent at hand, and counts every item of an unread kind there, as before.
    fn unread_in(&self, name: &str, agent: Option<&AgentId>) -> Vec<Message> {
        let Ok(Some(bytes)) = crate::if_there::bytes(&self.dir.join(name)) else {
            return Vec::new();
        };
        let mark = match crate::if_there::text(&self.dir.join(format!("{name}{MARK_SUFFIX}"))) {
            Err(_) => 0,
            Ok(None) => return Vec::new(),
            Ok(Some(t)) => t.trim().parse::<u64>().unwrap_or(0),
        };
        let (records, _) = read_records(&bytes);
        let waiting = records.iter().filter(|m| match agent {
            Some(agent) => counts_as_unread(m, agent),
            None => is_unread_kind(m),
        });
        // An older node's run: as the broker takes it (t-15601).
        let above = match self.above_in(name) {
            Ok(Some(above)) => above,
            Ok(None) => Above {
                doubt: doubt_of_mark_alone(mark, waiting.filter_map(|m| number(&m.id))),
                ..Above::default()
            },
            Err(_) => Above::default(),
        };
        records
            .into_iter()
            .filter(|m| {
                number(&m.id).is_some_and(|n| n > mark.max(above.doubt) && !above.also.contains(&n))
            })
            .collect()
    }
}

/// The run a file in the folder is for, by its name.
fn run_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    (name.len() == 32
        && name
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    .then(|| name.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn message(n: u64, body: &str) -> Message {
        Message {
            id: format!("m-{n}"),
            provenance: Provenance {
                from: AgentId::new("mac/agent-40"),
                kind: "remote".into(),
                node: "mac".into(),
                project: "p".into(),
                name: String::new(),
            },
            to: "agent-1".into(),
            body: body.into(),
            refs: vec!["a.rs".into()],
            at_ms: 7,
            reply_to: Some("m-3".into()),
            kind: "message",
            task_acceptance: None,
            remote: Some(Box::new(RemoteId {
                node: "mac".into(),
                id: "m-99".into(),
            })),
            post_id: None,
            broadcast: None,
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-inbox-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn got(store: &InboxStore, ring: &[Message]) -> Vec<(Want, Vec<Message>)> {
        store
            .wants()
            .into_iter()
            .map(|w| {
                let items = ring
                    .iter()
                    .filter(|m| w.whole || number(&m.id).unwrap() > w.after)
                    .cloned()
                    .collect();
                (w, items)
            })
            .collect()
    }

    /// A restart dropped an unread notice of a changed role and, with it, every message after it: the reader did not know its kind.
    #[test]
    fn every_kind_the_broker_files_is_read_back_and_hides_nothing_after_it() {
        for word in INBOX_KINDS {
            let mut bytes = MAGIC.to_vec();
            let mut notice = message(1, "a notice");
            notice.kind = word;
            bytes.extend(encode(&notice));
            bytes.extend(encode(&message(2, "after it")));
            let (got, good) = read_records(&bytes);
            let got: Vec<_> = got.iter().map(|m| (m.kind, m.body.as_str())).collect();
            assert_eq!(got, [(word, "a notice"), ("message", "after it")]);
            assert_eq!(good, bytes.len(), "{word}");
        }
    }

    /// The program of an older version reads a newer one's file after going back: a kind it does not know is a plain message to it.
    #[test]
    fn a_kind_of_a_newer_version_reads_as_a_message() {
        let mut bytes = MAGIC.to_vec();
        let mut newer = message(1, "from later");
        newer.kind = "not_known_here";
        bytes.extend(encode(&newer));
        bytes.extend(encode(&message(2, "after it")));
        let (got, good) = read_records(&bytes);
        let got: Vec<_> = got.iter().map(|m| (m.kind, m.body.as_str())).collect();
        assert_eq!(got, [("message", "from later"), ("message", "after it")]);
        assert_eq!(good, bytes.len());
        // Whose word it is stays as it was filed.
        let (first, _) = read_records(&bytes);
        assert_eq!(first[0].provenance, newer.provenance);
        assert_eq!(first[0].remote, newer.remote);
        // A record without a kind, or with one that is no word, is broken as before: reading ends there.
        for broken in [r#""kind":7"#, r#""not_kind":"message""#] {
            let text = String::from_utf8(encode(&message(1, "x"))[4..].to_vec()).unwrap();
            let text = text.replace(r#""kind":"message""#, broken);
            let mut bytes = MAGIC.to_vec();
            bytes.extend(u32::try_from(text.len()).unwrap().to_be_bytes());
            bytes.extend(text.as_bytes());
            bytes.extend(encode(&message(2, "after it")));
            let (got, good) = read_records(&bytes);
            assert!(got.is_empty() && good == MAGIC.len(), "{broken}: {good}");
        }
    }

    #[test]
    fn a_quiet_writer_retries_failed_writes_and_keeps_new_mail_on_the_next_pass() {
        let d = dir("quiet-retry");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let agent = AgentId::new("agent-1");
        let run = [7u8; 16];
        store.bind(&agent, run).unwrap();
        let mark = store.mark_path(&run);
        let ring = store.path(&run);
        // Both destinations are temporarily unavailable, even though no message arrived.
        for path in [&mark, &ring] {
            std::fs::create_dir(path).unwrap();
        }
        store.write_marks(vec![(agent.clone(), 0)]);
        store.write(got(&store, &[]));
        for path in [&mark, &ring] {
            std::fs::remove_dir(path).unwrap();
        }
        store.write_marks(vec![(agent.clone(), 0)]);
        store.write(got(&store, &[]));
        assert_eq!(std::fs::read_to_string(mark).unwrap(), "0");
        assert_eq!(std::fs::read(&ring).unwrap(), MAGIC);
        assert!(!store.wants()[0].whole);
        // The writer sleeps after a quiet pass. Mail arriving then must reach disk in one pass.
        store.write_marks(vec![(agent, 0)]);
        store.write(got(&store, &[]));
        store.write(got(&store, &[message(1, "next")]));
        assert_eq!(
            read_records(&std::fs::read(ring).unwrap()).0,
            vec![message(1, "next")]
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_wake_outcome_preserves_the_next_message_across_restart() {
        let mut bytes = MAGIC.to_vec();
        let items = vec![
            message(1, "before"),
            Message {
                kind: "delivery_outcome",
                ..message(2, "notice=started count=1 route=host reason=ok")
            },
            message(3, "after"),
        ];
        for item in &items {
            bytes.extend(encode(item));
        }
        assert_eq!(read_records(&bytes), (items, bytes.len()));
    }

    /// t-15601: a run file an older node kept: `items`, and the mark alone, read up to `mark` (no `.read-also` file).
    fn older_nodes_run(d: &Path, run: &[u8; 16], mark: u64, items: &[Message]) {
        let mut bytes = MAGIC.to_vec();
        for m in items {
            bytes.extend(encode(m));
        }
        std::fs::write(d.join(hex(run)), bytes).unwrap();
        std::fs::write(
            d.join(format!("{}{MARK_SUFFIX}", hex(run))),
            format!("{mark}"),
        )
        .unwrap();
    }

    /// The run's own item: the hub's copy of its channel post, filed with the run as its recipient (ADR-0147 Amendment B).
    fn own_post(n: u64, agent: &AgentId) -> Message {
        Message {
            provenance: Provenance {
                from: agent.clone(),
                ..message(n, "").provenance.clone()
            },
            post_id: Some("0123456789abcdef0123456789abcdef".to_string()),
            ..message(n, "the run's own post")
        }
    }

    fn unread_numbers(store: &InboxStore, run: &[u8; 16], agent: &AgentId) -> Vec<u64> {
        store
            .unread_of_run(run, agent)
            .iter()
            .filter_map(|m| number(&m.id))
            .collect()
    }

    /// t-15601: the items in doubt above a mark kept alone are the ones that count as unread for the run, never its own, as the
    /// broker judges them (`Mesh::restore_mark_alone`). The run's own item, its twenty-first above the mark, does not tip the count
    /// past a page: the twenty of others stay unread.
    #[test]
    fn an_older_nodes_run_does_not_count_its_own_item_toward_a_page() {
        let d = dir("mark-alone-own-page");
        let (store, _) = InboxStore::open(&d, 10).unwrap();
        let run = [3u8; 16];
        let agent = AgentId::new("agent-1");
        let mut items: Vec<Message> = (6..=25).map(|n| message(n, "from another")).collect();
        items.push(own_post(26, &agent));
        older_nodes_run(&d, &run, 5, &items);
        assert_eq!(
            unread_numbers(&store, &run, &agent),
            (6..=26).collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-15601: nor does the run's own item right after the mark stand as the one the agent skipped: twenty-one of others after it
    /// are a page and one only by their own count, and the first of them is not right after the mark.
    #[test]
    fn an_older_nodes_run_does_not_take_its_own_item_for_the_skipped_one_after_the_mark() {
        let d = dir("mark-alone-own-skipped");
        let (store, _) = InboxStore::open(&d, 10).unwrap();
        let run = [3u8; 16];
        let agent = AgentId::new("agent-1");
        let mut items = vec![own_post(6, &agent)];
        items.extend((7..=27).map(|n| message(n, "from another")));
        older_nodes_run(&d, &run, 5, &items);
        assert_eq!(
            unread_numbers(&store, &run, &agent),
            (6..=27).collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// The page itself: a page of others above the mark stays unread, and one more is in doubt, taken as read (the broker's rule).
    #[test]
    fn an_older_nodes_run_keeps_a_page_of_others_unread_and_takes_one_more_as_read() {
        let d = dir("mark-alone-page");
        let (store, _) = InboxStore::open(&d, 10).unwrap();
        let run = [3u8; 16];
        let agent = AgentId::new("agent-1");
        older_nodes_run(
            &d,
            &run,
            5,
            &(6..=25).map(|n| message(n, "a page")).collect::<Vec<_>>(),
        );
        assert_eq!(
            unread_numbers(&store, &run, &agent),
            (6..=25).collect::<Vec<_>>()
        );
        older_nodes_run(
            &d,
            &run,
            5,
            &(6..=26)
                .map(|n| message(n, "a page and one"))
                .collect::<Vec<_>>(),
        );
        assert_eq!(unread_numbers(&store, &run, &agent), Vec::<u64>::new());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Records read back as written; a short tail, a corrupt record and another header read as what came before them (no panic).
    #[test]
    fn a_file_reads_back_up_to_its_last_good_record() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(encode(&message(5, "first")));
        bytes.extend(encode(&message(6, "second")));
        let whole = bytes.len();
        assert_eq!(
            read_records(&bytes).0,
            vec![message(5, "first"), message(6, "second")]
        );
        assert_eq!(read_records(&bytes).1, whole);
        // Every kind the broker gives an item reads back as itself (t-2155: the hub's plan-limit notice too).
        for k in [
            "message",
            "ask",
            "reply",
            "handoff",
            "delivery_failed",
            "delivery_waiting",
            "delivery_outcome",
            "presence",
            "quota_changed",
            "workspace_held",
            "flow",
            "job_done",
        ] {
            let m = Message {
                kind: k,
                ..message(9, "kind")
            };
            let mut one = MAGIC.to_vec();
            one.extend(encode(&m));
            assert_eq!(read_records(&one).0, vec![m], "{k}");
        }
        // A short tail (a kill in the middle of an append).
        let mut short = bytes.clone();
        short.extend(&encode(&message(7, "third"))[..9]);
        assert_eq!(read_records(&short).0.len(), 2);
        assert_eq!(read_records(&short).1, whole);
        // A corrupt record, and a length past any record.
        let mut corrupt = bytes.clone();
        corrupt.extend([0, 0, 0, 3, b'{', b'x', b'}']);
        corrupt.extend(encode(&message(8, "after the bad one")));
        assert_eq!(read_records(&corrupt).0.len(), 2);
        let mut huge = bytes.clone();
        huge.extend([0xff, 0xff, 0xff, 0xff, 1, 2, 3]);
        assert_eq!(read_records(&huge).0.len(), 2);
        // Another version or no header: nothing.
        let mut other = bytes.clone();
        other[7] = 2;
        assert!(read_records(&other).0.is_empty());
        assert!(read_records(b"").0.is_empty());
        assert!(read_records(&bytes[..5]).0.is_empty());
    }

    /// t-3741: a person's message keeps its sender, kind and display name across a restart; an item written before the name (no
    /// `from_name`) reads back with none, and an agent's item is written without the key, as before.
    #[test]
    fn a_persons_message_keeps_its_name_and_an_older_record_reads_without_one() {
        let person = Message {
            provenance: Provenance {
                from: AgentId::new("person:person-2"),
                kind: "person".into(),
                node: "hub".into(),
                project: String::new(),
                name: "Deniz".into(),
            },
            refs: Vec::new(),
            reply_to: None,
            ..message(9, "Run the tests.")
        };
        let mut one = MAGIC.to_vec();
        one.extend(encode(&person));
        assert_eq!(read_records(&one).0, vec![person]);
        let agent = encode(&message(5, "first"));
        assert!(!String::from_utf8_lossy(&agent).contains("from_name"));
        // A record written before the field: the same bytes an older node wrote.
        let older = br#"{"id":"m-4","from":"mac/agent-40","from_kind":"remote","node":"mac","project":"p","to":"agent-1","body":"old","refs":[],"at_ms":7,"reply_to":null,"kind":"message","task_acceptance":null,"remote":null}"#;
        let mut file = MAGIC.to_vec();
        file.extend(u32::try_from(older.len()).unwrap().to_be_bytes());
        file.extend(older);
        let got = read_records(&file).0;
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].body.as_str(), got[0].provenance.name.as_str()),
            ("old", "")
        );
    }

    /// ADR-0192: a copy of a message to every agent keeps its mark across a restart; a mark that is not whole reads back as none.
    #[test]
    fn a_broadcast_mark_is_kept_and_one_that_is_not_whole_is_dropped() {
        let marked = Message {
            broadcast: Some(Box::new(BroadcastMark {
                id: "0123456789abcdef0123456789abcdef".into(),
                wake: true,
            })),
            ..message(9, "everyone")
        };
        let mut one = MAGIC.to_vec();
        one.extend(encode(&marked));
        assert_eq!(read_records(&one).0, vec![marked.clone()]);
        // A mark without its wake, or with an id the hub does not write, reads back as none; the record itself is kept.
        for mark in [
            json!({"id": "0123456789abcdef0123456789abcdef"}),
            json!({"id": "b-1", "wake": true}),
        ] {
            let mut v: Value = serde_json::from_slice(&encode(&marked)[4..]).unwrap();
            v["broadcast"] = mark;
            let body = v.to_string().into_bytes();
            let mut two = MAGIC.to_vec();
            two.extend((body.len() as u32).to_be_bytes());
            two.extend(body);
            let back = read_records(&two).0;
            assert_eq!(back.len(), 1);
            assert_eq!(back[0].broadcast, None);
            assert_eq!(back[0].body, "everyone");
        }
    }

    /// ADR-0147 Amendment B: a copy of a channel post keeps the hub's post id across a restart; an item without one is written without
    /// the key, as before; a value that is not a post id reads back as none (the record itself is kept).
    #[test]
    fn a_post_id_is_kept_and_a_value_that_is_not_one_is_dropped() {
        const POST: &str = "5f0c2a9e7d3b41c8a6e1f4b2d9c07a13";
        let post = Message {
            post_id: Some(POST.into()),
            ..message(9, "posted")
        };
        let mut one = MAGIC.to_vec();
        one.extend(encode(&post));
        assert_eq!(read_records(&one).0, vec![post]);
        assert!(!String::from_utf8_lossy(&encode(&message(5, "first"))).contains("post_id"));
        for bad in [
            "\"5F0C2A9E7D3B41C8A6E1F4B2D9C07A13\"",
            "\"5f0c\"",
            "\"\"",
            "17",
            "null",
        ] {
            let record = format!(
                r#"{{"id":"m-4","from":"mac/agent-40","from_kind":"remote","node":"mac","project":"p","to":"agent-1","body":"b","refs":[],"at_ms":7,"reply_to":null,"kind":"message","task_acceptance":null,"remote":null,"post_id":{bad}}}"#
            );
            let mut file = MAGIC.to_vec();
            file.extend(u32::try_from(record.len()).unwrap().to_be_bytes());
            file.extend(record.as_bytes());
            let got = read_records(&file).0;
            assert_eq!(got.len(), 1, "{bad}");
            assert_eq!(got[0].post_id, None, "{bad}");
        }
    }

    /// A run bound with no file starts one from the ring; appends follow; past the ring's count the file is written again (through a
    /// rename) with the newest only; an unbound run's file goes; the sweep removes a file of a run no agent runs as.
    #[test]
    fn a_runs_file_follows_the_ring_within_its_bounds_and_goes_with_the_run() {
        let d = dir("bounds");
        let (mut store, highest) = InboxStore::open(&d, 3).unwrap();
        assert_eq!(highest, 0);
        let agent = AgentId::new("agent-1");
        let run = [7u8; 16];
        assert_eq!(
            store.bind(&agent, run).map(|r| r.messages),
            Some(Vec::new())
        );
        assert_eq!(
            store.bind(&agent, run).map(|r| r.messages),
            None,
            "the same run binds once"
        );
        let mut ring = vec![message(1, "a"), message(2, "b")];
        let g = got(&store, &ring);
        store.write(g);
        let path = d.join(hex(&run));
        assert_eq!(read_records(&std::fs::read(&path).unwrap()).0, ring);
        ring.push(message(3, "c"));
        let g = got(&store, &ring);
        store.write(g);
        assert_eq!(read_records(&std::fs::read(&path).unwrap()).0.len(), 3);
        // Past the ring's count the file keeps taking appends (headroom up to twice the count); past that, marked, then written again
        // from the whole ring: the newest three.
        for n in 4..=6 {
            ring.push(message(n, "more"));
            ring.remove(0);
            let g = got(&store, &ring);
            store.write(g);
            assert_eq!(
                read_records(&std::fs::read(&path).unwrap()).0.len(),
                n as usize,
                "appended"
            );
        }
        ring.push(message(7, "past the headroom"));
        ring.remove(0);
        let g = got(&store, &ring);
        store.write(g);
        let g = got(&store, &ring);
        store.write(g);
        let back = read_records(&std::fs::read(&path).unwrap()).0;
        assert_eq!(back, ring, "the newest only");
        // A new store (a node restart) sees the highest number, and binding the run gives the items back.
        let (mut again, highest) = InboxStore::open(&d, 3).unwrap();
        assert_eq!(highest, 7);
        assert_eq!(
            again.bind(&agent, run).map(|r| r.messages),
            Some(ring.clone())
        );
        // A file of a run nobody runs as goes in the sweep; the bound one stays.
        let stale = d.join(hex(&[9u8; 16]));
        std::fs::write(&stale, MAGIC).unwrap();
        std::fs::write(d.join("0123.tmp-1-2"), b"x").unwrap();
        again.sweep(&[]);
        assert!(!stale.exists());
        assert!(!d.join("0123.tmp-1-2").exists());
        assert!(path.exists());
        // The run ends: its file goes.
        again.unbind(&agent);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517894: a run's file that cannot be read now is not written over: its messages come back once it can be.
    #[cfg(unix)]
    #[test]
    fn an_inbox_that_cannot_be_read_is_not_written_over() {
        let d = dir("unreadable");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let (agent, run) = (AgentId::new("agent-1"), [7u8; 16]);
        store.bind(&agent, run);
        let old = vec![message(1, "a"), message(2, "b")];
        let g = got(&store, &old);
        store.write(g);
        store.write_marks(vec![(agent.clone(), 1)]);
        let (path, mark) = (d.join(hex(&run)), store.mark_path(&run));
        seal(&path, 0o000);
        seal(&mark, 0o000);
        // The node starts again.
        if let Ok((mut again, _)) = InboxStore::open(&d, 10) {
            again.bind(&agent, run);
            let new = vec![message(9, "new")];
            let g = got(&again, &new);
            again.write(g);
            again.write_marks(vec![(agent.clone(), 0)]);
        }
        seal(&path, 0o600);
        seal(&mark, 0o600);
        let back = read_records(&std::fs::read(&path).unwrap()).0;
        assert_eq!(
            back.iter().take(2).collect::<Vec<_>>(),
            old.iter().collect::<Vec<_>>()
        );
        assert_eq!(std::fs::read_to_string(&mark).unwrap().trim(), "1");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// agent-113's review of ff1715987: a file that holds the ring's full count takes `inbox_capacity` more appends before it is written
    /// again once, so a busy run is not written whole on every new item.
    #[test]
    fn a_full_file_takes_a_rings_worth_of_appends_before_one_rewrite() {
        let d = dir("headroom");
        let capacity = 5;
        let (mut store, _) = InboxStore::open(&d, capacity).unwrap();
        let agent = AgentId::new("agent-1");
        let run = [4u8; 16];
        let path = d.join(hex(&run));
        assert_eq!(
            store.bind(&agent, run).map(|r| r.messages),
            Some(Vec::new())
        );
        let mut ring: Vec<Message> = (1..=capacity as u64).map(|n| message(n, "first")).collect();
        let g = got(&store, &ring);
        store.write(g);
        assert_eq!(
            read_records(&std::fs::read(&path).unwrap()).0.len(),
            capacity,
            "a full ring"
        );
        // Each new item is appended: the file grows and is never written again meanwhile (its first records stay).
        let mut next = capacity as u64;
        for k in 1..=capacity {
            next += 1;
            ring.push(message(next, "new"));
            ring.remove(0);
            let g = got(&store, &ring);
            store.write(g);
            let on_disk = read_records(&std::fs::read(&path).unwrap()).0;
            assert_eq!(on_disk.len(), capacity + k, "append {k}");
            assert_eq!(on_disk[0].id, "m-1", "not written again yet");
        }
        // One more passes the headroom: one rewrite, with the ring's newest count.
        next += 1;
        ring.push(message(next, "new"));
        ring.remove(0);
        let g = got(&store, &ring);
        store.write(g);
        let g = got(&store, &ring);
        store.write(g);
        let on_disk = read_records(&std::fs::read(&path).unwrap()).0;
        assert_eq!(on_disk, ring);
        assert!(
            std::fs::read_dir(&d)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().contains(".tmp")),
            "no temporary file left"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-13860: the file of a run that has had no message is left as it is when the run is bound again (a node restart), and the next
    /// message is appended to it.
    #[test]
    fn a_whole_empty_file_is_not_written_again() {
        let d = dir("empty-kept");
        let agent = AgentId::new("agent-1");
        let run = [9u8; 16];
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        store.bind(&agent, run).unwrap();
        assert!(store.wants()[0].whole, "no file yet");
        store.write(got(&store, &[]));
        let path = store.path(&run);
        assert_eq!(std::fs::read(&path).unwrap(), MAGIC);
        drop(store);
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        assert!(store.bind(&agent, run).unwrap().known);
        assert!(!store.wants()[0].whole, "written again unchanged");
        store.write(got(&store, &[message(1, "first")]));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            read_records(&bytes),
            (vec![message(1, "first")], bytes.len())
        );
        // An empty file, without the header, is no whole one.
        std::fs::write(&path, b"").unwrap();
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        store.bind(&agent, run).unwrap();
        assert!(store.wants()[0].whole);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file with a broken tail is written again from the ring at the next pass, never appended after the break.
    #[test]
    fn a_broken_file_is_written_again_not_appended_to() {
        let d = dir("broken");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let agent = AgentId::new("agent-1");
        let run = [3u8; 16];
        let path = d.join(hex(&run));
        let mut bytes = MAGIC.to_vec();
        bytes.extend(encode(&message(5, "kept")));
        bytes.extend([0, 0, 0, 9, 1]);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            store.bind(&agent, run).map(|r| r.messages),
            Some(vec![message(5, "kept")])
        );
        let ring = vec![message(5, "kept"), message(6, "new")];
        let g = got(&store, &ring);
        store.write(g);
        assert_eq!(read_records(&std::fs::read(&path).unwrap()).0, ring);
        let (b, good) = read_records(&std::fs::read(&path).unwrap());
        assert_eq!(b.len(), 2);
        assert_eq!(
            good,
            std::fs::read(&path).unwrap().len(),
            "whole, no broken tail"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0211: a run that takes kept inboxes holds their items (the union, in number order, and the lowest read mark) at once, but the
    /// kept files go only once its own whole file is written; a run another launch bound in its place takes nothing.
    #[test]
    fn an_adopted_inbox_goes_only_once_the_new_runs_file_holds_it() {
        let d = dir("adopt");
        let (mut store, _) = InboxStore::open(&d, 8).unwrap();
        let a = AgentId::new("a");
        // Two kept runs of one conversation (a crash after an earlier hand-over left the first): [1] read up to 1, [2] up to 3.
        store.bind(&a, [1; 16]);
        store.write(got(&store, &[message(1, "one"), message(2, "two")]));
        store.write_marks(vec![(a.clone(), 1)]);
        store.bound.remove(&a);
        store.bind(&a, [2; 16]);
        store.write(got(&store, &[message(2, "two"), message(3, "three")]));
        store.write_marks(vec![(a.clone(), 3)]);
        store.bound.remove(&a);
        store.bind(&a, [9; 16]);
        assert!(
            store.adopt(&a, [8; 16], &[[1; 16], [2; 16]]).is_none(),
            "not the run that is bound"
        );
        let r = store.adopt(&a, [9; 16], &[[1; 16], [2; 16]]).unwrap();
        assert_eq!(
            r.messages
                .iter()
                .map(|m| m.body.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        assert_eq!(
            r.mark,
            Some(1),
            "the lowest mark: nothing taken as read that one of them had not read"
        );
        assert_eq!(store.adopting(&a), [[1; 16], [2; 16]]);
        assert!(
            d.join(hex(&[1; 16])).exists() && d.join(hex(&[2; 16])).exists(),
            "kept until written"
        );
        assert!(store.take_adopted_done().is_empty());
        store.write(got(&store, &r.messages));
        assert!(!d.join(hex(&[1; 16])).exists() && !d.join(hex(&[2; 16])).exists());
        assert!(!d.join(format!("{}{MARK_SUFFIX}", hex(&[2; 16]))).exists());
        assert_eq!(
            store.take_adopted_done(),
            [(a.clone(), [1; 16]), (a.clone(), [2; 16])]
        );
        assert!(store.adopting(&a).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn above(also: &[u64], doubt: u64) -> Above {
        Above {
            also: also.iter().copied().collect(),
            doubt,
        }
    }

    /// t-15593: what a run read above its mark is kept in a file of its own, which the mark's file knows nothing of. Every run has it: a
    /// run without one was kept by an older node (t-15601).
    #[test]
    fn what_a_run_read_above_its_mark_is_kept_beside_it() {
        let d = dir("above");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let a = AgentId::new("a");
        let run = [5u8; 16];
        let name = hex(&run);
        let file = d.join(format!("{name}.read-also"));
        assert_eq!(store.bind(&a, run).unwrap().above, None);
        store.write_above(vec![(a.clone(), above(&[], 0))]);
        assert_eq!(
            above_of(&name, &std::fs::read_to_string(&file).unwrap()),
            Some(above(&[], 0))
        );
        store.write(got(&store, &[1, 2, 3, 4].map(|n| message(n, "x"))));
        store.write_marks(vec![(a.clone(), 1)]);
        store.write_above(vec![(a.clone(), above(&[3, 4], 7))]);
        assert_eq!(std::fs::read_to_string(store.mark_path(&run)).unwrap(), "1");
        // A restart gives both back, and the count of what a run never read knows them.
        let (mut again, highest) = InboxStore::open(&d, 10).unwrap();
        assert_eq!(highest, 4, "not taken for an inbox file");
        let r = again.bind(&a, run).unwrap();
        assert_eq!((r.mark, r.above), (Some(1), Some(above(&[3, 4], 7))));
        assert!(again.unread_of_run(&run, &a).is_empty(), "2 is in doubt");
        // Unchanged, it is not written again.
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        again.write_above(vec![(a.clone(), above(&[3, 4], 7))]);
        assert!(!file.exists());
        // One that is torn, of another run or not ours says nothing at all.
        assert_eq!(above_of(&name, &text), Some(above(&[3, 4], 7)));
        for bad in [
            &text[..text.len() - 1],
            &text[..text.len() - 2],
            text.strip_prefix(&name).unwrap(),
            &text.replace("05", "06"),
            &text.replace(" 7\n", "\n"),
            &format!("{text}9\n"),
            &text.replace("\n4", "\n-4"),
            "",
            "3",
        ] {
            assert_eq!(above_of(&name, bad), None, "{bad:?}");
        }
        // There but torn, it is not an older node's: nothing is in doubt.
        std::fs::write(&file, &text[..text.len() - 1]).unwrap();
        let (mut torn, _) = InboxStore::open(&d, 10).unwrap();
        assert_eq!(torn.bind(&a, run).unwrap().above, Some(above(&[], 0)));
        assert_eq!(torn.unread_of_run(&run, &a).len(), 3);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(torn.unread_of_run(&run, &a).len(), 3, "a few stay unread");
        // It goes with the run, and the sweep takes another run's.
        again.write_above(vec![(a.clone(), above(&[4], 0))]);
        let stale = d.join(format!("{}.read-also", hex(&[9u8; 16])));
        std::fs::write(&stale, "").unwrap();
        again.sweep(&[]);
        assert!(file.exists() && !stale.exists());
        again.unbind(&a);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15601: of an ended run that an older node kept, no sender is told that what is in doubt was never read.
    #[test]
    fn what_is_in_doubt_in_an_ended_run_is_no_unread_mail() {
        let d = dir("above-ended");
        let (mut store, _) = InboxStore::open(&d, 100).unwrap();
        let a = AgentId::new("a");
        let run = [5u8; 16];
        store.bind(&a, run);
        let items: Vec<_> = (2..=40).map(|n| message(n, "x")).collect();
        store.write(got(&store, &items));
        store.write_marks(vec![(a.clone(), 1)]);
        assert!(store.unread_of_run(&run, &a).is_empty());
        store.write_above(vec![(a.clone(), above(&[], 30))]);
        assert_eq!(store.unread_of_run(&run, &a).len(), 10);
        store.write_above(vec![(a.clone(), above(&[], 0))]);
        assert_eq!(store.unread_of_run(&run, &a).len(), 39);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15593: a file that cannot be read now is not written over: what it holds goes to the broker first.
    #[test]
    fn numbers_that_could_not_be_read_are_given_back_before_they_are_written() {
        let d = dir("above-unread");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let a = AgentId::new("a");
        let run = [5u8; 16];
        let file = d.join(format!("{}.read-also", hex(&run)));
        // A folder in its place cannot be read as a file on any system.
        std::fs::create_dir(&file).unwrap();
        assert_eq!(store.bind(&a, run).unwrap().above, Some(above(&[], 0)));
        assert!(store
            .write_above(vec![(a.clone(), above(&[8], 0))])
            .is_empty());
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, above_text(&hex(&run), &above(&[6], 0))).unwrap();
        let back = store.write_above(vec![(a.clone(), above(&[8], 0))]);
        assert_eq!(back, [(a.clone(), above(&[6], 0))]);
        store.write_above(vec![(a.clone(), above(&[6, 8], 0))]);
        let (mut again, _) = InboxStore::open(&d, 10).unwrap();
        assert_eq!(again.bind(&a, run).unwrap().above, Some(above(&[6, 8], 0)));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15593 with ADR-0211: of two kept runs, what both had read is read; with one that an older node kept, that is not known.
    #[test]
    fn a_run_that_takes_kept_inboxes_takes_what_each_of_them_had_read() {
        let d = dir("above-adopt");
        let (mut store, _) = InboxStore::open(&d, 8).unwrap();
        let a = AgentId::new("a");
        let items = [1, 2, 3, 4].map(|n| message(n, "x"));
        for (run, mark, kept) in [
            ([1; 16], 1, Some(above(&[3, 4], 2))),
            ([2; 16], 3, Some(above(&[], 0))),
            ([3; 16], 3, None),
        ] {
            store.bind(&a, run);
            store.write(got(&store, &items));
            store.write_marks(vec![(a.clone(), mark)]);
            store.write_above(kept.into_iter().map(|k| (a.clone(), k)).collect());
            store.bound.remove(&a);
        }
        store.bind(&a, [9; 16]);
        let old = store.adopt(&a, [9; 16], &[[1; 16], [3; 16]]).unwrap();
        assert_eq!((old.mark, old.above), (Some(1), None));
        let r = store.adopt(&a, [9; 16], &[[1; 16], [2; 16]]).unwrap();
        assert_eq!((r.mark, r.above), (Some(1), Some(above(&[3], 2))));
        store.write(got(&store, &r.messages));
        assert!(!store.above_path(&hex(&[1; 16])).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0147: a run's read mark is written beside its inbox, given back when the run is bound again (a node restart), and goes with
    /// the run (its end, or the sweep of a run nobody runs as).
    #[test]
    fn a_runs_read_mark_is_kept_with_it_and_goes_with_it() {
        let d = dir("mark");
        let (mut store, _) = InboxStore::open(&d, 10).unwrap();
        let agent = AgentId::new("agent-1");
        let run = [5u8; 16];
        let bound = store.bind(&agent, run).unwrap();
        assert_eq!(bound.mark, None, "a new run has no mark");
        store.write_marks(vec![(agent.clone(), 12)]);
        let mark = d.join(format!("{}.read", hex(&run)));
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "12");
        // A mark that did not move is not written again; a lower one never lowers it.
        std::fs::remove_file(&mark).unwrap();
        store.write_marks(vec![(agent.clone(), 12), (agent.clone(), 3)]);
        assert!(!mark.exists());
        store.write_marks(vec![(agent.clone(), 14)]);
        // A node restart: the run bound again gets its mark back; the mark file is not taken for an inbox file.
        let (mut again, highest) = InboxStore::open(&d, 10).unwrap();
        assert_eq!(highest, 0);
        assert_eq!(again.bind(&agent, run).unwrap().mark, Some(14));
        // The sweep keeps a bound run's mark and removes another run's.
        let stale = d.join(format!("{}.read", hex(&[9u8; 16])));
        std::fs::write(&stale, "4").unwrap();
        again.sweep(&[]);
        assert!(!stale.exists());
        assert!(mark.exists());
        again.unbind(&agent);
        assert!(!mark.exists(), "the run ended: its mark goes");
        let _ = std::fs::remove_dir_all(&d);
    }
}
