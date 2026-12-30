//! ADR-0199 Amendment C: the pictures of an agent's conversation, kept on its machine for the windows that may read the conversation.
//!
//! Apart from the uploads ([`crate::attachments`]), whose file goes once the agent has read it: these are copies, in a folder no agent is
//! given a right to (`<data>/chat-images/<agent>/<id>`), private to the account, never named to anyone by a path. A picture is found
//! by the agent and its 16-byte id alone; one that is not there, not there any more, or another agent's is the same [`Error::Unknown`].
//!
//! A copy is made before its message goes ([`ChatImages::stage`]), since the agent's own file may be gone right after, but only a message
//! that was given to the agent keeps it ([`ChatImages::settle`]). Until then it is a `.wait` file, which counts into the bounds and is
//! removed when its message is refused, cancelled or given up ([`ChatImages::unstage`]), or by the sweep after a node that ended between.
use crate::attachments::{agent_folder, format_of, private_folder, CHUNK, IMAGE};
use agora_platform::ConfinedDir;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Seek, Write};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

pub(crate) const FOLDER: &str = "chat-images";
/// The bounds of Amendment C item 3; the oldest pictures go first.
const LIMITS: Limits = Limits {
    agent: 64 * 1024 * 1024,
    machine: 512 * 1024 * 1024,
    files: 1024,
};
/// A picture is kept this long at most, however long its agent runs.
const AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy)]
struct Limits {
    agent: u64,
    machine: u64,
    /// An agent's most pictures, so that many tiny ones do not fill a folder that is read at each new one.
    files: usize,
}

#[derive(Debug)]
pub(crate) enum Error {
    /// Not kept here (any more), or no picture of this agent.
    Unknown,
    /// No piece of this number.
    Index,
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::NotFound {
            Self::Unknown
        } else {
            Self::Io(e)
        }
    }
}

/// One piece of a picture, at most [`CHUNK`] bytes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub mime: &'static str,
    pub size: u64,
    pub total: u32,
    pub data: Vec<u8>,
}

struct Kept {
    agent: OsString,
    name: OsString,
    len: u64,
    at: SystemTime,
    /// Its message waits: it counts, and no other picture takes its place.
    waits: bool,
}

pub(crate) struct ChatImages {
    data: PathBuf,
    limits: Limits,
    /// One writer at a time, so that two pictures kept at once do not both pass the bounds. A read does not take it.
    writing: Mutex<()>,
    /// One read at a time: each reads up to a piece into memory.
    reading: Mutex<()>,
    /// The pictures of messages under way or waiting behind a turn, by agent: the sweep leaves their files.
    staged: Mutex<BTreeSet<(String, [u8; 16])>>,
}

fn name_of(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

fn waiting_name(id: &[u8; 16]) -> String {
    format!("{}.wait", name_of(id))
}

fn is_picture(name: &OsStr) -> bool {
    name.to_str().is_some_and(|n| {
        n.len() == 32
            && n.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

impl ChatImages {
    pub(crate) fn new(data: PathBuf) -> Self {
        Self {
            data,
            limits: LIMITS,
            writing: Mutex::default(),
            reading: Mutex::default(),
            staged: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn staged(&self) -> MutexGuard<'_, BTreeSet<(String, [u8; 16])>> {
        self.staged.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn root(&self, create: bool) -> io::Result<ConfinedDir> {
        let data = ConfinedDir::open_root(&self.data)?;
        if create {
            private_folder(&data, FOLDER)
        } else {
            data.subdir(FOLDER.as_ref(), false)
        }
    }

    /// Copies `bytes` as the picture `id` of a message to `agent` that is about to go. Its type, by the leading bytes. A picture there
    /// already is left as it is: an id is never given other bytes.
    pub(crate) fn stage(
        &self,
        agent: &str,
        id: &[u8; 16],
        bytes: &[u8],
    ) -> Result<&'static str, Error> {
        let (mime, _) = format_of(bytes).map_err(|_| Error::Unknown)?;
        let len = bytes.len() as u64;
        if !agent_folder(agent) || bytes.len() > IMAGE || len > self.limits.agent {
            return Err(Error::Unknown);
        }
        let _one = self.lock();
        let root = self.root(true)?;
        let dir = private_folder(&root, agent)?;
        let name = name_of(id);
        if dir.entry(name.as_ref())?.is_some() {
            return Ok(mime);
        }
        self.expect(agent, id);
        let wait = waiting_name(id);
        if dir.entry(wait.as_ref())?.is_some() {
            return Ok(mime);
        }
        if !self.make_room(&root, agent, len)? {
            return Err(Error::Unknown);
        }
        let tmp = format!(".{name}.part");
        // One left by a node that ended while it wrote.
        match dir.remove_file(tmp.as_ref()) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut file = dir.create_new(tmp.as_ref(), 0o600)?;
        let written = file
            .write_all(bytes)
            .and_then(|()| dir.rename_over(&file, tmp.as_ref(), wait.as_ref()));
        if let Err(e) = written {
            let _ = dir.remove_owned(&file, tmp.as_ref());
            return Err(e.into());
        }
        Ok(mime)
    }

    /// The picture's message still waits (also one an earlier node took in): its copy stays.
    pub(crate) fn expect(&self, agent: &str, id: &[u8; 16]) {
        self.staged().insert((agent.to_owned(), *id));
    }

    /// The message was given to the agent: its picture is the conversation's now. Nothing when no copy waits.
    pub(crate) fn settle(&self, agent: &str, id: &[u8; 16]) -> Result<(), Error> {
        let _one = self.lock();
        self.staged().remove(&(agent.to_owned(), *id));
        let Some((_, dir)) = self.folder(agent)? else {
            return Ok(());
        };
        let wait = waiting_name(id);
        if dir.entry(wait.as_ref())?.is_none() {
            return Ok(());
        }
        Ok(dir.move_into(wait.as_ref(), &dir, name_of(id).as_ref())?)
    }

    /// The message was not given: nothing of its picture stays. A picture the conversation has already is not touched.
    pub(crate) fn unstage(&self, agent: &str, id: &[u8; 16]) -> io::Result<()> {
        let _one = self.lock();
        self.staged().remove(&(agent.to_owned(), *id));
        let Some((_, dir)) = self.folder(agent)? else {
            return Ok(());
        };
        match dir.remove_file(waiting_name(id).as_ref()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// The agent's folder and the one it is in; `None` when it has none.
    fn folder(&self, agent: &str) -> io::Result<Option<(ConfinedDir, ConfinedDir)>> {
        if !agent_folder(agent) {
            return Ok(None);
        }
        let found = self
            .root(false)
            .and_then(|root| root.subdir(agent.as_ref(), false).map(|dir| (root, dir)));
        match found {
            Ok(both) => Ok(Some(both)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The piece `index` of the picture `id` of `agent`'s conversation.
    pub(crate) fn read(&self, agent: &str, id: &[u8; 16], index: u32) -> Result<Piece, Error> {
        if !agent_folder(agent) {
            return Err(Error::Unknown);
        }
        let _one = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.root(false)?.subdir(agent.as_ref(), false)?;
        // A message that waits behind a turn is in the conversation already. It may be given between two looks: the third finds it.
        let name = name_of(id);
        let missing = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
        let mut file = match dir.open_read(name.as_ref()) {
            Err(e) if missing(&e) => match dir.open_read(waiting_name(id).as_ref()) {
                Err(e) if missing(&e) => dir.open_read(name.as_ref())?,
                other => other?,
            },
            other => other?,
        };
        let size = file.metadata()?.len();
        if size == 0 || size > IMAGE as u64 {
            return Err(Error::Unknown);
        }
        let mut start = [0u8; 12];
        let head = usize::try_from(size).map_or(start.len(), |s| s.min(start.len()));
        file.read_exact(&mut start[..head])?;
        let (mime, _) = format_of(&start[..head]).map_err(|_| Error::Unknown)?;
        let total = size.div_ceil(CHUNK as u64) as u32;
        if index >= total {
            return Err(Error::Index);
        }
        file.seek(io::SeekFrom::Start(u64::from(index) * CHUNK as u64))?;
        let mut data = Vec::new();
        file.take(CHUNK as u64).read_to_end(&mut data)?;
        Ok(Piece {
            mime,
            size,
            total,
            data,
        })
    }

    /// The agent left the list: its pictures go with it.
    pub(crate) fn forget(&self, agent: &str) -> io::Result<()> {
        if !agent_folder(agent) {
            return Ok(());
        }
        let _one = self.lock();
        self.staged().retain(|(a, _)| a != agent);
        match self.root(false) {
            Ok(root) => root.remove_tree(agent.as_ref()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Removes what is older than [`AGE`], or than `at_most` says for its agent. How many went. Run with the conversations' own retention.
    pub(crate) fn sweep(
        &self,
        now: SystemTime,
        at_most: impl Fn(&str) -> Option<Duration>,
    ) -> io::Result<usize> {
        let _one = self.lock();
        let root = match self.root(false) {
            Ok(root) => root,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e),
        };
        let mut gone = 0;
        for k in kept(&root)?.into_iter().filter(|k| !k.waits) {
            let most = k.agent.to_str().and_then(&at_most);
            let most = most.map_or(AGE, |m| m.min(AGE));
            // One from the future (the clock was set back) has no age yet.
            if now.duration_since(k.at).is_ok_and(|age| age >= most) {
                root.subdir(&k.agent, false)?.remove_file(&k.name)?;
                gone += 1;
            }
        }
        Ok(gone)
    }

    /// Removes the copies whose message is neither under way nor waiting: a node ended between the copy and the message. How
    /// many went. Goes by no clock; first run once the waiting messages of an earlier node were taken up.
    pub(crate) fn left_over(&self) -> io::Result<usize> {
        let _one = self.lock();
        let root = match self.root(false) {
            Ok(root) => root,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e),
        };
        let staged = self.staged().clone();
        let mut gone = 0;
        for folder in folders(&root)? {
            let expected: BTreeSet<String> = staged
                .iter()
                .filter(|(agent, _)| folder == *OsStr::new(agent))
                .map(|(_, id)| waiting_name(id))
                .collect();
            let dir = root.subdir(&folder, false)?;
            let mut left = Vec::new();
            dir.visit(|e| {
                let name = e.name.to_str().unwrap_or_default();
                // No copy is being written: the caller holds the writers' lock.
                let copy = name.ends_with(".wait") || name.ends_with(".part");
                if !e.is_dir && copy && !expected.contains(name) {
                    left.push(e.name);
                }
                ControlFlow::Continue(())
            })?;
            for name in &left {
                dir.remove_file(name)?;
            }
            gone += left.len();
        }
        Ok(gone)
    }

    /// The agents that have pictures here.
    pub(crate) fn agents(&self) -> Vec<String> {
        let all = self.root(false).and_then(|root| folders(&root));
        let names = all.unwrap_or_default().into_iter();
        names.filter_map(|n| n.into_string().ok()).collect()
    }

    /// Lets go of the oldest until `len` more bytes fit for `agent` and for the machine. `false`, and none goes, when the copies of messages
    /// that wait leave no room for them.
    fn make_room(&self, root: &ConfinedDir, agent: &str, len: u64) -> io::Result<bool> {
        let mut kept = kept(root)?;
        kept.sort_by_key(|k| k.at);
        let mine = |k: &Kept| k.agent == *OsStr::new(agent);
        let waits = |of: &dyn Fn(&Kept) -> bool| -> (u64, usize) {
            let all = kept.iter().filter(|k| k.waits && of(k));
            all.fold((0, 0), |(bytes, n), k| (bytes + k.len, n + 1))
        };
        let (of_mine, files_of_mine) = waits(&mine);
        if of_mine + len > self.limits.agent
            || files_of_mine >= self.limits.files
            || waits(&|_| true).0 + len > self.limits.machine
        {
            return Ok(false);
        }
        let mut of_agent: u64 = kept.iter().filter(|k| mine(k)).map(|k| k.len).sum();
        let mut files = kept.iter().filter(|k| mine(k)).count();
        let mut of_all: u64 = kept.iter().map(|k| k.len).sum();
        for k in kept.iter().filter(|k| !k.waits) {
            let over_agent =
                mine(k) && (of_agent + len > self.limits.agent || files >= self.limits.files);
            if !over_agent && of_all + len <= self.limits.machine {
                continue;
            }
            root.subdir(&k.agent, false)?.remove_file(&k.name)?;
            of_all -= k.len;
            if mine(k) {
                of_agent -= k.len;
                files -= 1;
            }
        }
        Ok(true)
    }
}

fn kept(root: &ConfinedDir) -> io::Result<Vec<Kept>> {
    let mut kept = Vec::new();
    for folder in folders(root)? {
        let dir = root.subdir(&folder, false)?;
        dir.visit(|e| {
            let name = e.name.to_str().unwrap_or_default();
            let waits = name.strip_suffix(".wait");
            if !e.is_dir && is_picture(waits.unwrap_or(name).as_ref()) {
                let waits = waits.is_some();
                kept.push(Kept {
                    agent: folder.clone(),
                    name: e.name,
                    len: e.len,
                    at: e.modified,
                    waits,
                });
            }
            ControlFlow::Continue(())
        })?;
    }
    Ok(kept)
}

fn folders(root: &ConfinedDir) -> io::Result<Vec<OsString>> {
    let mut all = Vec::new();
    root.visit(|e| {
        if e.is_dir && e.name.to_str().is_some_and(agent_folder) {
            all.push(e.name);
        }
        ControlFlow::Continue(())
    })?;
    Ok(all)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn store(tag: &str, limits: Limits) -> ChatImages {
        let data = std::env::temp_dir().join(format!("chat-images-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir(&data).unwrap();
        ChatImages {
            limits,
            ..ChatImages::new(data)
        }
    }

    impl ChatImages {
        /// A picture of a message that was given.
        fn keep(&self, agent: &str, id: &[u8; 16], b: &[u8]) -> Result<&'static str, Error> {
            let mime = self.stage(agent, id, b)?;
            self.settle(agent, id).map(|()| mime)
        }
    }

    /// The files of an agent's folder.
    fn files(s: &ChatImages, agent: &str) -> Vec<String> {
        let all = std::fs::read_dir(s.data.join(FOLDER).join(agent)).unwrap();
        let mut all: Vec<_> = all
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn a_picture_stays_only_once_its_message_was_given() {
        let s = store("given", LIMITS);
        // It is read while its message waits.
        s.stage("agent-1", &[2; 16], &png(60)).unwrap();
        assert_eq!(there(&s, "agent-1"), vec![2]);
        // Refused: nothing of it stays. Tried again with the same id: one file.
        s.unstage("agent-1", &[2; 16]).unwrap();
        assert!(files(&s, "agent-1").is_empty());
        for _ in 0..2 {
            s.stage("agent-1", &[2; 16], &png(60)).unwrap();
        }
        assert_eq!(files(&s, "agent-1"), [waiting_name(&[2; 16])]);
        // Given: what comes later does not take it back.
        for _ in 0..2 {
            s.settle("agent-1", &[2; 16]).unwrap();
        }
        s.unstage("agent-1", &[2; 16]).unwrap();
        s.stage("agent-1", &[2; 16], &png(60)).unwrap();
        assert_eq!(files(&s, "agent-1"), [name_of(&[2; 16])]);
        // Nothing waits for these, and no folder is made for them.
        s.settle("agent-2", &[2; 16]).unwrap();
        s.unstage("agent-2", &[2; 16]).unwrap();
        assert_eq!(s.agents(), ["agent-1"]);
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn what_waits_counts_and_no_picture_takes_its_place() {
        let limits = Limits {
            agent: 300,
            machine: 500,
            files: 4,
        };
        let s = store("waits", limits);
        s.keep("agent-1", &[1; 16], &png(100)).unwrap();
        for id in [2, 3] {
            s.stage("agent-1", &[id; 16], &png(100)).unwrap();
        }
        // Full: the kept one goes, then nothing more fits, and what waits stays.
        s.stage("agent-1", &[4; 16], &png(100)).unwrap();
        assert!(s.stage("agent-1", &[5; 16], &png(100)).is_err());
        assert_eq!(there(&s, "agent-1"), vec![2, 3, 4]);
        // The machine's bound: a new one that cannot fit lets nothing go.
        s.keep("agent-2", &[6; 16], &png(150)).unwrap();
        assert!(s.stage("agent-3", &[7; 16], &png(201)).is_err());
        assert_eq!(there(&s, "agent-2"), vec![6]);
        // One that no message waits for any more makes room again.
        s.unstage("agent-1", &[2; 16]).unwrap();
        s.stage("agent-1", &[5; 16], &png(100)).unwrap();
        assert_eq!(there(&s, "agent-1"), vec![3, 4, 5]);
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn the_sweep_takes_a_copy_whose_node_ended_before_its_message_went() {
        let s = store("orphan", LIMITS);
        s.keep("agent-1", &[1; 16], &png(50)).unwrap();
        for id in [2, 3] {
            s.stage("agent-1", &[id; 16], &png(50)).unwrap();
        }
        let sweep = |s: &ChatImages| s.left_over().unwrap();
        assert_eq!(sweep(&s), 0, "their messages are under way");
        // The next node knows one message that waits still.
        let next = ChatImages::new(s.data.clone());
        next.expect("agent-1", &[3; 16]);
        std::fs::write(s.data.join(FOLDER).join("agent-1/.x.part"), b"half").unwrap();
        assert_eq!(sweep(&next), 2);
        assert_eq!(there(&next, "agent-1"), vec![1, 3]);
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    fn png(len: usize) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend((b.len()..len).map(|i| i as u8));
        b
    }

    /// Sets when a picture was kept, as the disk has it.
    fn kept_at(s: &ChatImages, agent: &str, id: u8, at: SystemTime) {
        let path = s.data.join(FOLDER).join(agent).join(name_of(&[id; 16]));
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(at).unwrap();
    }

    fn there(s: &ChatImages, agent: &str) -> Vec<u8> {
        (0..=9)
            .filter(|id| s.read(agent, &[*id; 16], 0).is_ok())
            .collect()
    }

    #[test]
    fn a_picture_is_read_back_in_pieces_and_only_by_its_own_agent_and_id() {
        let s = store("pieces", LIMITS);
        let bytes = png(CHUNK * 2 + 5);
        assert!(matches!(
            s.read("agent-1", &[1; 16], 0),
            Err(Error::Unknown)
        ));
        assert_eq!(s.keep("agent-1", &[1; 16], &bytes).unwrap(), "image/png");
        let mut whole = Vec::new();
        for index in 0..3 {
            let p = s.read("agent-1", &[1; 16], index).unwrap();
            assert_eq!(
                (p.mime, p.size, p.total),
                ("image/png", bytes.len() as u64, 3)
            );
            whole.extend(p.data);
        }
        assert_eq!(whole, bytes);
        assert!(matches!(s.read("agent-1", &[1; 16], 3), Err(Error::Index)));
        for (agent, id) in [("agent-2", 1), ("agent-1", 2), ("../agent-1", 1), ("", 1)] {
            assert!(
                matches!(s.read(agent, &[id; 16], 0), Err(Error::Unknown)),
                "{agent} {id}"
            );
        }
        // An id keeps its first bytes.
        s.keep("agent-1", &[1; 16], &png(20)).unwrap();
        assert_eq!(
            s.read("agent-1", &[1; 16], 0).unwrap().size,
            bytes.len() as u64
        );
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn exactly_one_piece_is_one_piece() {
        let s = store("one", LIMITS);
        s.keep("agent-1", &[1; 16], &png(CHUNK)).unwrap();
        assert_eq!(s.read("agent-1", &[1; 16], 0).unwrap().total, 1);
        assert!(matches!(s.read("agent-1", &[1; 16], 1), Err(Error::Index)));
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn only_the_four_types_are_kept_and_none_over_eight_mebibytes() {
        let s = store("types", LIMITS);
        for bad in [
            b"<svg xmlns=".to_vec(),
            Vec::new(),
            b"RIFF1234WAVE".to_vec(),
            png(IMAGE + 1),
        ] {
            assert!(s.keep("agent-1", &[1; 16], &bad).is_err());
        }
        assert!(s.keep("agent-x", &[1; 16], &png(20)).is_err());
        assert!(there(&s, "agent-1").is_empty());
        s.keep("agent-1", &[1; 16], &png(IMAGE)).unwrap();
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn the_oldest_go_first_for_an_agent_and_for_the_machine() {
        let limits = Limits {
            agent: 300,
            machine: 500,
            files: 4,
        };
        let s = store("room", limits);
        let now = SystemTime::now();
        let hour = Duration::from_secs(3600);
        for (agent, id, age) in [
            ("agent-1", 1, 5),
            ("agent-1", 2, 9),
            ("agent-1", 3, 1),
            ("agent-2", 4, 7),
        ] {
            s.keep(agent, &[id; 16], &png(100)).unwrap();
            kept_at(&s, agent, id, now - hour * age);
        }
        // The agent's own bound: its oldest goes, the other agent's older one stays.
        s.keep("agent-1", &[5; 16], &png(100)).unwrap();
        assert_eq!(
            (there(&s, "agent-1"), there(&s, "agent-2")),
            (vec![1, 3, 5], vec![4])
        );
        // The machine's: the oldest of all, whoever's it is.
        s.keep("agent-2", &[6; 16], &png(200)).unwrap();
        assert_eq!(
            (there(&s, "agent-1"), there(&s, "agent-2")),
            (vec![1, 3, 5], vec![6])
        );
        // Many small ones: four files are the most.
        for id in [7, 8, 9] {
            s.keep("agent-3", &[id; 16], &png(9)).unwrap();
            kept_at(&s, "agent-3", id, now - hour * u32::from(id));
        }
        std::fs::remove_dir_all(s.data.join(FOLDER).join("agent-1")).unwrap();
        for id in [1, 2] {
            s.keep("agent-3", &[id; 16], &png(9)).unwrap();
        }
        assert_eq!(there(&s, "agent-3"), vec![1, 2, 7, 8]);
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn a_picture_goes_after_thirty_days_and_with_its_agent() {
        let s = store("age", LIMITS);
        let now = SystemTime::now();
        for (agent, id, days) in [
            ("agent-1", 1, 31),
            ("agent-1", 2, 29),
            ("agent-2", 3, 1),
            ("agent-3", 4, 1),
        ] {
            s.keep(agent, &[id; 16], &png(50)).unwrap();
            kept_at(&s, agent, id, now - DAY * days);
        }
        assert_eq!(s.agents().len(), 3);
        // agent-3's conversation is kept for no time once it ended.
        let at_most = |agent: &str| (agent == "agent-3").then_some(Duration::ZERO);
        assert_eq!(s.sweep(now, at_most).unwrap(), 2);
        assert_eq!(there(&s, "agent-1"), vec![2]);
        assert_eq!(there(&s, "agent-2"), vec![3]);
        assert!(there(&s, "agent-3").is_empty());
        s.forget("agent-1").unwrap();
        s.forget("agent-9").unwrap();
        assert!(there(&s, "agent-1").is_empty());
        assert_eq!(there(&s, "agent-2"), vec![3]);
        std::fs::remove_dir_all(&s.data).unwrap();
    }

    #[test]
    fn a_part_left_by_a_node_that_ended_is_written_over() {
        let s = store("part", LIMITS);
        s.keep("agent-1", &[1; 16], &png(50)).unwrap();
        let dir = s.data.join(FOLDER).join("agent-1");
        std::fs::write(dir.join(format!(".{}.part", name_of(&[2; 16]))), b"half").unwrap();
        assert!(matches!(
            s.read("agent-1", &[2; 16], 0),
            Err(Error::Unknown)
        ));
        s.keep("agent-1", &[2; 16], &png(60)).unwrap();
        assert_eq!(s.read("agent-1", &[2; 16], 0).unwrap().size, 60);
        std::fs::remove_dir_all(&s.data).unwrap();
    }
}
