//! t-17018 (ADR-0090 decision 5): the prompts a person queued behind a chat agent's turn, kept on this machine while they wait, so they
//! are still sent when the node restarts under an agent the holder keeps (an update). The conversation's file cannot serve: secret values
//! are replaced in it, it is up to a second late, and it does not tell a prompt that waits from one sent in that second.
//!
//! **Where.** `<data>/transcripts/<agent id>.prompts.json`, beside the conversation and under its rules (the folder `0700`, the file
//! `0600`; an owner-only ACL on Windows), replaced whole. Never sent to the hub or the holder. It goes with the conversation (a forgotten
//! agent, `agora history purge`), when nothing waits any more, and at a node's start for every agent that is not taken up. A node told
//! to keep no conversation (`chat.history_max_bytes` 0) keeps no prompt either.
//!
//! **What.** The run it is for (a prompt never reaches another process), the prompts in the order they wait with their exact words and
//! their images' file names, and the ids of the last [`ENDED`] that were sent.
//! Until the conversation writer catches up, their words are kept separately from the queue for display only (t-18426).
//! A prompt holding a node secret, or any while those cannot be read, is not kept; nor is a task's prompt, whose card goes back to the board (ADR-0095).
//!
//! **The mark.** A prompt is `waiting` until its send begins; the send's own thread writes `going` before the line is given to the
//! agent, and takes the prompt out once it knows how that ended. So a node that finds `waiting` may send, and one that finds `going`
//! never does: nobody can say whether the agent has it. When the mark cannot be written and the file cannot be removed either, the prompt
//! is not sent. A prompt a person takes back leaves the file before anyone is told it is dropped.
//!
//! **No sync.** Written with [`agora_platform::write_private_quick`]: it outlives the node's process, not the machine's power, and
//! neither does the agent it is for. A file that does not parse, or of a later format, holds nothing.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use agora_core::AgentId;
use serde_json::{json, Value};

use crate::attachments::Image;

/// How many sent prompts the file remembers, for a conversation whose last second was not written.
const ENDED: usize = 16;
/// No file of this node's is longer: 8 waiting prompts of 64 KiB, every byte escaped, and what stands beside them.
const MAX_FILE: u64 = 4 * 1024 * 1024;
const VERSION: u64 = 1;
/// The highest id a seeded conversation gives.
const MAX_TAG: u64 = crate::chat::MAX_SEEDED_ID;
const SUFFIX: &str = ".prompts.json";

/// A prompt that waits, as the person sent it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Prompt {
    /// The id of its entry in the conversation.
    pub tag: u64,
    pub at_ms: u64,
    pub text: String,
    pub images: Vec<KeptImage>,
    /// Its send began and is not known to have ended.
    pub going: bool,
    /// Read back: one of its images is not in the agent's folder any more, so it is never sent (not without its picture).
    pub image_gone: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeptImage {
    pub id: [u8; 16],
    pub image: Image,
}

/// What a take-up finds.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Found {
    pub prompts: Vec<Prompt>,
    pub ended: Vec<u64>,
    pub sent: Vec<Prompt>,
    pub gap: u64,
}

#[derive(Default)]
struct Book {
    run: [u8; 16],
    prompts: Vec<Prompt>,
    ended: VecDeque<u64>,
    sent: Vec<Prompt>,
    /// Highest sent id whose words no longer fit, for a restart before the conversation caught up.
    gap: u64,
    /// The run ended. The writer may remove its file when the recovered entries have reached the conversation.
    closed_at: Option<u64>,
    /// What the person throws away while the adapter is asked ([`KeptPrompts::set_aside`]): never written, so no next node sends it. One
    /// entry for each cancel that names a prompt.
    aside: Vec<u64>,
}

#[derive(Default)]
struct Slot {
    book: Mutex<Book>,
    /// One writer at a time, each with the newest book, so an older state never lands on a newer one. Taken before `book`.
    write: Mutex<()>,
}

/// The kept prompts of one node.
pub(crate) struct KeptPrompts {
    dir: PathBuf,
    slots: Mutex<BTreeMap<AgentId, Arc<Slot>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl KeptPrompts {
    /// `transcripts`: the folder of the node's conversations.
    pub(crate) fn new(transcripts: PathBuf) -> Self {
        Self {
            dir: transcripts,
            slots: Mutex::default(),
        }
    }

    fn slot(&self, agent: &AgentId) -> Option<Arc<Slot>> {
        lock(&self.slots).get(agent).cloned()
    }

    /// `prompt` waits behind the turn of `agent`'s `run`: noted in memory, so it can be called under the supervisor's lock (nothing may
    /// take the prompt out of the queue before it is known here). [`Self::save`] writes it, once that lock is let go.
    pub(crate) fn wait(&self, agent: &AgentId, run: [u8; 16], prompt: Prompt) {
        let slot = Arc::clone(lock(&self.slots).entry(agent.clone()).or_default());
        let mut b = lock(&slot.book);
        if b.run != run {
            *b = Book {
                run,
                ..Book::default()
            };
        }
        b.prompts.push(prompt);
    }

    /// Writes what waits for `agent` as it is now; an agent with nothing waiting needs no file. When it cannot be written the file goes,
    /// as an older one is not true any more; an error is returned only when that fails too.
    pub(crate) fn save(&self, agent: &AgentId) -> io::Result<()> {
        let Some(slot) = self.slot(agent) else {
            return Ok(());
        };
        let _one = lock(&slot.write);
        let bytes = {
            let b = lock(&slot.book);
            let waits = b.prompts.iter().any(|p| !b.aside.contains(&p.tag));
            (waits || !b.ended.is_empty()).then(|| encode(&b))
        };
        let path = path(&self.dir, agent)?;
        let Some(bytes) = bytes else {
            return remove(&path);
        };
        let written = agora_platform::ensure_private_dir(&self.dir)
            .and_then(|()| agora_platform::write_private_quick(&path, &bytes));
        match written {
            Ok(()) => Ok(()),
            Err(e) => {
                // Operational log, not UI text.
                crate::log_line!("prompts: {}: not kept: {:?}", agent.as_str(), e.kind());
                remove(&path)
            }
        }
    }

    /// The send of `tag` begins: marked before its line is given to the agent. An error: the file may still say that it waits, so it
    /// must not be sent. A prompt that is not kept needs no mark.
    pub(crate) fn going(&self, agent: &AgentId, tag: u64) -> io::Result<()> {
        if self.change(agent, tag, |p| p.going = true) {
            self.save(agent)?;
        }
        Ok(())
    }

    /// The line of `tag` was certainly not given (the node stops): it waits again.
    pub(crate) fn not_given(&self, agent: &AgentId, tag: u64) -> bool {
        let kept = self.change(agent, tag, |p| p.going = false);
        kept && self.save(agent).is_ok()
    }

    fn change(&self, agent: &AgentId, tag: u64, f: impl FnOnce(&mut Prompt)) -> bool {
        let Some(slot) = self.slot(agent) else {
            return false;
        };
        let mut b = lock(&slot.book);
        let found = b.prompts.iter_mut().find(|p| p.tag == tag);
        found.map(f).is_some()
    }

    /// Whether `tag` is kept (as far as this node knows; the file may have failed). One set aside is not.
    pub(crate) fn holds(&self, agent: &AgentId, tag: u64) -> bool {
        self.slot(agent).is_some_and(|s| {
            let b = lock(&s.book);
            b.prompts.iter().any(|p| p.tag == tag) && !b.aside.contains(&tag)
        })
    }

    /// `tags` wait no more: sent (`sent`, remembered for a while), or taken back. Written before the caller tells anyone; `false` when
    /// the file may still name them.
    pub(crate) fn take_out(&self, agent: &AgentId, tags: &[u64], sent: bool) -> bool {
        let Some(slot) = self.slot(agent) else {
            return true;
        };
        {
            let mut b = lock(&slot.book);
            let before = b.prompts.len();
            if sent {
                let Book { prompts, sent, .. } = &mut *b;
                sent.extend(prompts.extract_if(.., |p| tags.contains(&p.tag)));
                // Completions need not be in the increasing id order the reader checks.
                sent.sort_unstable_by_key(|p| p.tag);
            } else {
                b.prompts.retain(|p| !tags.contains(&p.tag));
            }
            if b.prompts.len() == before {
                return true;
            }
            if sent {
                b.ended.extend(tags);
                b.ended.make_contiguous().sort_unstable();
                while b.ended.len() > ENDED {
                    if let Some(old) = b.ended.pop_front() {
                        if let Some(i) = b.sent.iter().position(|p| p.tag == old) {
                            b.sent.remove(i);
                            b.gap = b.gap.max(old);
                        }
                    }
                }
            }
        }
        self.save(agent).is_ok()
    }

    /// The conversation writer has saved these entries. A failed cleanup must leave the queue intact.
    pub(crate) fn written(&self, agent: &AgentId, high: u64) {
        let Some(slot) = self.slot(agent) else { return };
        let _one = lock(&slot.write);
        let bytes = {
            let mut b = lock(&slot.book);
            if let Some(last) = b.closed_at {
                if high >= last {
                    b.closed_at = None;
                    drop(b);
                    if let Ok(file) = path(&self.dir, agent) {
                        let _ = remove(&file);
                    }
                }
                return;
            }
            let before = b.sent.len();
            b.sent.retain(|p| p.tag > high);
            let cleared = b.gap != 0 && b.gap <= high;
            if cleared {
                b.gap = 0;
            }
            if b.sent.len() == before && !cleared {
                return;
            }
            encode(&b)
        };
        if let Ok(file) = path(&self.dir, agent) {
            let _ = agora_platform::write_private_quick(&file, &bytes);
        }
    }

    /// The person asks to drop `tags`, which wait: they leave the file first, so a failure can still be answered with nothing dropped, and
    /// no [`Self::save`] writes them again (t-17692: one for a prompt typed meanwhile) until [`Self::aside_over`]. An error: the file may
    /// still name them, and they are not set aside.
    pub(crate) fn set_aside(&self, agent: &AgentId, tags: &[u64]) -> io::Result<()> {
        let Some(slot) = self.slot(agent) else {
            return Ok(());
        };
        lock(&slot.book).aside.extend(tags);
        let saved = self.save(agent);
        if saved.is_err() {
            self.aside_over(agent, tags);
        }
        saved
    }

    /// The cancel that set `tags` aside is over: what of them is kept still is written by the next [`Self::save`].
    pub(crate) fn aside_over(&self, agent: &AgentId, tags: &[u64]) {
        let Some(slot) = self.slot(agent) else {
            return;
        };
        let mut b = lock(&slot.book);
        for tag in tags {
            if let Some(i) = b.aside.iter().position(|t| t == tag) {
                b.aside.swap_remove(i);
            }
        }
    }

    /// The agent's conversation is forgotten, and its prompts with it. A write on its way ends first, and a later one finds nothing.
    pub(crate) fn forget(&self, agent: &AgentId) {
        let slot = lock(&self.slots).remove(agent);
        if let Some(slot) = slot {
            let _one = lock(&slot.write);
            *lock(&slot.book) = Book::default();
            let _ = path(&self.dir, agent).and_then(|p| remove(&p));
        }
    }

    /// A take-up of `agent`, whose process is `run`: what its file holds for that very run, and that is this node's from now on.
    pub(crate) fn take_up(&self, agent: &AgentId, run: [u8; 16]) -> Found {
        let Some(book) = path(&self.dir, agent)
            .and_then(|p| read(&p))
            .ok()
            .flatten()
            .filter(|b| b.run == run)
        else {
            return Found::default();
        };
        let found = Found {
            prompts: book.prompts.clone(),
            sent: book.sent.clone(),
            gap: book.gap,
            ended: book.ended.iter().copied().collect(),
        };
        let slot = Slot {
            book: Mutex::new(book),
            write: Mutex::default(),
        };
        lock(&self.slots).insert(agent.clone(), Arc::new(slot));
        found
    }

    /// t-17901: what the file of an agent this start did not take up says, whatever run it was kept for (its process ended, or was not
    /// found again after an update), and whether that is the agent's last run. Keep no queue for it. If recovering sent words,
    /// remember just the id through which the writer must save before removing this file.
    pub(crate) fn left_behind(&self, agent: &AgentId, run: Option<[u8; 16]>) -> (Found, bool) {
        let book = path(&self.dir, agent).and_then(|p| read(&p)).ok().flatten();
        let Some(b) = book else {
            return Default::default();
        };
        let last_run = run == Some(b.run);
        if last_run && (!b.sent.is_empty() || b.gap != 0) {
            let last = b
                .prompts
                .iter()
                .chain(&b.sent)
                .map(|p| p.tag)
                .chain([b.gap])
                .max();
            let slot = Arc::clone(lock(&self.slots).entry(agent.clone()).or_default());
            lock(&slot.book).closed_at = last;
        }
        let found = Found {
            prompts: b.prompts,
            sent: b.sent,
            gap: b.gap,
            ended: b.ended.into_iter().collect(),
        };
        (found, last_run)
    }

    /// At a node's start: the files of agents it did not take up go, as their processes ended or are not this node's.
    pub(crate) fn sweep(&self, kept: impl Fn(&str) -> bool) {
        let Ok(dir) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for item in dir.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let ours = match name.split_once(SUFFIX) {
                Some((agent, "")) => !kept(agent),
                // What a write left behind that the end of its node cut short.
                Some((_, rest)) => rest.starts_with(".tmp-"),
                None => false,
            };
            if ours {
                let _ = remove(&item.path());
            }
        }
    }
}

/// The file of `agent`, for an id that is a plain name.
fn path(dir: &Path, agent: &AgentId) -> io::Result<PathBuf> {
    crate::transcript::file_stem(agent.as_str())
        .map(|s| dir.join(format!("{s}{SUFFIX}")))
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

/// Removes the file of an agent whose conversation is deleted.
pub(crate) fn delete(dir: &Path, agent: &str) -> io::Result<()> {
    remove(&path(dir, &AgentId::new(agent))?)
}

fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn encode(b: &Book) -> Vec<u8> {
    fn records(b: &Book, items: &[Prompt]) -> Vec<Value> {
        items
        .iter()
        .filter(|p| !b.aside.contains(&p.tag))
        .map(|p| {
            let images: Vec<Value> = p
                .images
                .iter()
                .filter_map(|i| {
                    let name = i.image.path.file_name()?.to_str()?;
                    Some(json!({"id": i.id, "name": name, "mime": i.image.mime, "size": i.image.size,
                        "digest": i.image.digest}))
                })
                .collect();
            json!({"tag": p.tag, "at_ms": p.at_ms, "text": p.text, "images": images, "count": p.images.len(),
                "going": p.going})
        })
        .collect()
    }
    let mut file = json!({"version": VERSION, "run": b.run, "prompts": records(b, &b.prompts), "ended": b.ended,
        "gap": b.gap, "sent": records(b, &b.sent)});
    let bytes = file.to_string().into_bytes();
    if bytes.len() as u64 <= MAX_FILE {
        return bytes;
    }
    // Even an older node must read every waiting prompt. Yield the oldest sent words first, allowing for growth of the gap id.
    let mut excess = bytes.len() - MAX_FILE as usize + 20;
    let mut gap = b.gap;
    if let Some(sent) = file["sent"].as_array_mut() {
        while excess > 0 && !sent.is_empty() {
            let old = sent.remove(0);
            gap = gap.max(old["tag"].as_u64().unwrap_or_default());
            excess = excess.saturating_sub(old.to_string().len());
        }
    }
    file["gap"] = json!(gap);
    file.to_string().into_bytes()
}

/// A file as it was written, `None` for one that is not (torn, of a later format, or not this node's).
fn read(path: &Path) -> io::Result<Option<Book>> {
    let file = agora_platform::open_read_no_follow(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let images = path.parent().and_then(Path::parent).zip(agent_of(path));
    let images = images.map(|(data, agent)| data.join("attachments").join(agent));
    Ok(serde_json::from_slice(&bytes)
        .ok()
        .and_then(|v| decode(&v, images.as_deref())))
}

fn agent_of(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()?.strip_suffix(SUFFIX)
}

fn bytes_of<const N: usize>(v: &Value) -> Option<[u8; N]> {
    serde_json::from_value::<Vec<u8>>(v.clone())
        .ok()?
        .try_into()
        .ok()
}

fn decode(v: &Value, images: Option<&Path>) -> Option<Book> {
    if v["version"].as_u64() != Some(VERSION) {
        return None;
    }
    let ended: VecDeque<_> = v["ended"]
        .as_array()?
        .iter()
        .filter_map(Value::as_u64)
        .take(ENDED)
        .collect();
    let prompts = decode_records(&v["prompts"], images)?;
    let mut sent = decode_records(&v["sent"], images).unwrap_or_default();
    sent.retain(|p| ended.contains(&p.tag));
    Some(Book {
        run: bytes_of(&v["run"])?,
        prompts,
        sent,
        gap: v["gap"]
            .as_u64()
            .filter(|id| *id <= MAX_TAG)
            .unwrap_or_default(),
        ended,
        ..Book::default()
    })
}

fn decode_records(values: &Value, images: Option<&Path>) -> Option<Vec<Prompt>> {
    let mut last = 0;
    let mut prompts = Vec::new();
    for p in values.as_array()? {
        let tag = p["tag"].as_u64().filter(|t| *t > last && *t <= MAX_TAG)?;
        last = tag;
        let kept: Vec<KeptImage> = p["images"]
            .as_array()?
            .iter()
            .filter_map(|i| {
                // A plain name, so the path stays in the agent's own folder.
                let name = i["name"].as_str()?;
                if Path::new(name).file_name()?.to_str()? != name {
                    return None;
                }
                let path = images?.join(name);
                let size = i["size"].as_u64()?;
                let there = std::fs::symlink_metadata(&path).ok()?;
                (there.is_file() && there.len() == size).then_some(())?;
                Some(KeptImage {
                    id: bytes_of(&i["id"])?,
                    image: Image {
                        path,
                        size,
                        mime: i["mime"].as_str()?.to_string(),
                        digest: bytes_of(&i["digest"])?,
                    },
                })
            })
            .collect();
        prompts.push(Prompt {
            tag,
            at_ms: p["at_ms"].as_u64()?,
            text: p["text"].as_str()?.to_string(),
            image_gone: p["count"].as_u64() != Some(kept.len() as u64),
            images: kept,
            going: p["going"].as_bool()?,
        });
    }
    Some(prompts)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const RUN: [u8; 16] = [7; 16];

    /// A node's data folder, removed at the end.
    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("agora-kp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn node(&self) -> KeptPrompts {
            KeptPrompts::new(self.0.join("transcripts"))
        }
        fn file(&self) -> PathBuf {
            self.0.join("transcripts/agent-1.prompts.json")
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn agent() -> AgentId {
        AgentId::new("agent-1")
    }

    fn prompt(tag: u64, text: &str) -> Prompt {
        Prompt {
            tag,
            at_ms: 5,
            text: text.into(),
            images: Vec::new(),
            going: false,
            image_gone: false,
        }
    }

    fn waits(kept: &KeptPrompts, p: Prompt) {
        kept.wait(&agent(), RUN, p);
        kept.save(&agent()).unwrap();
    }

    /// What the next node finds: a new one on the same folder.
    fn next(data: &Data) -> Found {
        data.node().take_up(&agent(), RUN)
    }

    #[test]
    fn prompts_are_read_back_in_order_with_their_exact_words_and_only_for_their_run() {
        let data = Data::new("order");
        let kept = data.node();
        waits(&kept, prompt(3, "one \"quoted\"\n\u{1f600}\0"));
        waits(&kept, prompt(5, "two"));
        let found = next(&data);
        let all: Vec<_> = found.prompts.iter().map(|p| (p.tag, &*p.text)).collect();
        assert_eq!(all, [(3, "one \"quoted\"\n\u{1f600}\0"), (5, "two")]);
        assert_eq!(data.node().take_up(&agent(), [8; 16]), Found::default());
        // Another run's prompts are forgotten when this one's first waits.
        kept.wait(&agent(), [9; 16], prompt(1, "new run"));
        kept.save(&agent()).unwrap();
        assert_eq!(next(&data), Found::default());
        assert_eq!(data.node().take_up(&agent(), [9; 16]).prompts.len(), 1);
    }

    #[test]
    fn sent_words_are_optional_and_never_part_of_the_old_queue() {
        let data = Data::new("sent-format");
        let kept = data.node();
        waits(&kept, prompt(1, "delivered"));
        waits(&kept, prompt(2, "waiting"));
        assert!(kept.take_out(&agent(), &[1], true));
        let mut v: Value = serde_json::from_slice(&std::fs::read(data.file()).unwrap()).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["ended"], json!([1]));
        assert_eq!(v["prompts"].as_array().unwrap().len(), 1);
        assert_eq!(v["prompts"][0]["text"], "waiting");
        assert_eq!(next(&data).sent, [prompt(1, "delivered")]);
        let old = v.as_object_mut().unwrap();
        old.remove("sent");
        old.remove("gap");
        std::fs::write(data.file(), v.to_string()).unwrap();
        let found = next(&data);
        assert_eq!(found.prompts, [prompt(2, "waiting")]);
        assert_eq!(found.ended, [1]);
        assert!(found.sent.is_empty());
        kept.save(&agent()).unwrap();
        kept.forget(&agent());
        assert!(!data.file().exists());
    }

    #[test]
    fn waiting_prompts_fit_before_sent_words_even_when_every_byte_needs_escaping() {
        let words = "\0".repeat(64 * 1024);
        let b = Book {
            prompts: (17..=24).map(|id| prompt(id, &words)).collect(),
            sent: (1..=16).map(|id| prompt(id, &words)).collect(),
            ended: (1..=16).collect(),
            ..Book::default()
        };
        let bytes = encode(&b);
        assert!(bytes.len() as u64 <= MAX_FILE);
        let read = decode(&serde_json::from_slice(&bytes).unwrap(), None).unwrap();
        assert_eq!(read.prompts, b.prompts);
        assert!(read.gap > 0);
        assert_eq!(read.sent.first().unwrap().tag, read.gap + 1);
        assert_eq!(read.sent.last().unwrap().tag, 16);
    }

    #[test]
    fn a_prompt_is_marked_before_it_goes_and_remembered_once_it_went() {
        let data = Data::new("mark");
        let kept = data.node();
        waits(&kept, prompt(3, "a"));
        waits(&kept, prompt(4, "b"));
        kept.going(&agent(), 3).unwrap();
        assert!(next(&data).prompts[0].going);
        assert!(!next(&data).prompts[1].going);
        assert!(kept.not_given(&agent(), 3));
        assert!(!next(&data).prompts[0].going);
        assert!(kept.take_out(&agent(), &[3], true));
        assert_eq!(next(&data).ended, [3]);
        assert!(kept.take_out(&agent(), &[4], false));
        assert_eq!((next(&data).prompts.len(), next(&data).ended), (0, vec![3]));
        // The book is bounded.
        for tag in 10..60 {
            waits(&kept, prompt(tag, "x"));
            kept.take_out(&agent(), &[tag], true);
        }
        assert_eq!(next(&data).ended.len(), ENDED);
        assert_eq!(next(&data).ended.last(), Some(&59));
        // One that is not kept (a task's) needs no mark and changes nothing.
        kept.going(&agent(), 999).unwrap();
        assert!(!kept.not_given(&agent(), 999));
    }

    #[test]
    fn what_is_dropped_set_aside_or_forgotten_leaves_no_file() {
        let data = Data::new("gone");
        let kept = data.node();
        waits(&kept, prompt(3, "a"));
        assert!(data.file().exists());
        assert!(kept.take_out(&agent(), &[3], false));
        assert!(!data.file().exists());
        waits(&kept, prompt(4, "b"));
        kept.set_aside(&agent(), &[4]).unwrap();
        assert!(!data.file().exists());
        kept.save(&agent()).unwrap();
        assert!(!data.file().exists(), "still set aside");
        kept.aside_over(&agent(), &[4]);
        kept.save(&agent()).unwrap();
        assert!(data.file().exists());
        kept.forget(&agent());
        assert!(!data.file().exists());
        kept.save(&agent()).unwrap();
        assert!(!data.file().exists());
        // A node's start removes those of agents it did not take up, and what a cut-off write left, and nothing else.
        waits(&kept, prompt(5, "c"));
        let folder = data.0.join("transcripts");
        for name in [
            "agent-2.prompts.json",
            "agent-1.prompts.json.tmp-1-2",
            "agent-2.jsonl",
        ] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        kept.sweep(|a| a == "agent-1");
        let mut left: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["agent-1.prompts.json", "agent-2.jsonl"]);
    }

    /// t-17692: a prompt typed while a cancel throws others away is written without them, so a node killed then sends only that one. Once
    /// the cancel failed they are in the file again, in their order; two cancels are over when both are.
    #[test]
    fn what_is_set_aside_is_not_written_with_a_later_prompt() {
        let data = Data::new("aside");
        let kept = data.node();
        waits(&kept, prompt(3, "a"));
        waits(&kept, prompt(4, "b"));
        let written = || {
            let book = read(&data.file()).unwrap().unwrap();
            book.prompts.iter().map(|p| p.tag).collect::<Vec<_>>()
        };
        kept.set_aside(&agent(), &[3, 4]).unwrap();
        kept.set_aside(&agent(), &[3, 4]).unwrap();
        waits(&kept, prompt(5, "typed after"));
        assert_eq!(written(), [5]);
        assert!(!kept.holds(&agent(), 3) && kept.holds(&agent(), 5));
        kept.aside_over(&agent(), &[3, 4]);
        kept.save(&agent()).unwrap();
        assert_eq!(written(), [5], "the other cancel is out still");
        kept.aside_over(&agent(), &[3, 4]);
        kept.save(&agent()).unwrap();
        assert_eq!(written(), [3, 4, 5]);
        assert!(kept.holds(&agent(), 3));
    }

    /// A folder where the file should be: it can be neither written nor removed, so nothing may be sent on its account.
    #[test]
    fn a_mark_that_cannot_be_written_is_an_error() {
        let data = Data::new("blocked");
        let kept = data.node();
        waits(&kept, prompt(3, "a"));
        std::fs::remove_file(data.file()).unwrap();
        std::fs::create_dir_all(data.file().join("in the way")).unwrap();
        assert!(kept.going(&agent(), 3).is_err());
        assert!(kept.set_aside(&agent(), &[3]).is_err());
        assert!(!kept.take_out(&agent(), &[3], false));
        assert_eq!(next(&data), Found::default());
    }

    #[test]
    fn a_file_that_is_not_this_format_holds_nothing() {
        let data = Data::new("format");
        waits(&data.node(), prompt(3, "a"));
        let whole = std::fs::read_to_string(data.file()).unwrap();
        for bad in [
            "",
            &whole[..whole.len() / 2],
            &whole.replace("\"version\":1", "\"version\":2"),
            &whole.replace("\"tag\":3", "\"tag\":0"),
            &whole.replace("\"text\":\"a\"", "\"text\":1"),
            "[]",
        ] {
            assert_ne!(bad, whole);
            std::fs::write(data.file(), bad).unwrap();
            assert_eq!(next(&data), Found::default(), "{bad}");
        }
    }

    #[test]
    fn a_prompt_knows_when_one_of_its_images_is_gone() {
        let data = Data::new("image");
        let folder = data.0.join("attachments/agent-1");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.png"), "abc").unwrap();
        let image = KeptImage {
            id: [1; 16],
            image: Image {
                path: folder.join("a.png"),
                size: 3,
                mime: "image/png".into(),
                digest: [2; 32],
            },
        };
        let mut p = prompt(3, "look");
        p.images = vec![image.clone()];
        waits(&data.node(), p);
        let found = next(&data).prompts.remove(0);
        assert_eq!(found.images, [image]);
        assert!(!found.image_gone);
        // Out of the agent's folder, of another size, or gone: never sent without it.
        let whole = std::fs::read_to_string(data.file()).unwrap();
        std::fs::write(data.file(), whole.replace("a.png", "../agent-1/a.png")).unwrap();
        assert!(next(&data).prompts[0].image_gone);
        std::fs::write(data.file(), whole).unwrap();
        std::fs::write(folder.join("a.png"), "abcd").unwrap();
        assert!(next(&data).prompts[0].image_gone);
        std::fs::remove_file(folder.join("a.png")).unwrap();
        assert!(next(&data).prompts[0].image_gone);
    }
}
