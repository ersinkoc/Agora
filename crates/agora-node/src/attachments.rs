//! ADR-0199: private files for one live agent. The caller verifies typing rights and the live run before each operation.
use agora_platform::{ConfinedDir, EntryKind};
use ring::digest::{Context, SHA256};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const CHUNK: usize = 512 * 1024;
pub(crate) const IMAGE: usize = 8 * 1024 * 1024;
const HELD: usize = 32 * 1024 * 1024;
// ADR-0199 bounds both count and size. Tiny inputs must not fill a directory or the pending map.
const FILES: usize = 64;
const UPLOADS: usize = 16;
pub(crate) const PER_MESSAGE: usize = 6;
type Id = [u8; 16];

#[derive(Debug)]
pub(crate) enum Error {
    TooLarge(u32),
    TooMany(usize),
    Unsupported,
    Invalid,
    Field(&'static str),
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The types [`format_of`] decides, so a chat entry read back keeps an image only of one of them (ADR-0199 Amendment A).
pub(crate) const TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

pub(crate) fn format_of(bytes: &[u8]) -> Result<(&'static str, &'static str), Error> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(("image/png", "png"))
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Ok(("image/gif", "gif"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok(("image/webp", "webp"))
    } else {
        Err(Error::Unsupported)
    }
}

pub(crate) struct Chunk<'a> {
    pub id: Id,
    pub total: u32,
    pub index: u32,
    pub size: u64,
    pub mime: &'a str,
    pub data: &'a [u8],
}

impl Chunk<'_> {
    fn metadata(&self) -> [u8; 32] {
        let mut h = Context::new(&SHA256);
        h.update(&self.total.to_le_bytes());
        h.update(&self.size.to_le_bytes());
        h.update(self.mime.as_bytes());
        let mut key = [0; 32];
        key.copy_from_slice(h.finish().as_ref());
        key
    }
    fn fingerprint(&self) -> [u8; 32] {
        let mut h = Context::new(&SHA256);
        h.update(&self.metadata());
        h.update(&self.index.to_le_bytes());
        h.update(self.data);
        let mut key = [0; 32];
        key.copy_from_slice(h.finish().as_ref());
        key
    }
}
pub(crate) use agora_adapters::host::PromptImage as Image;
// ADR-0199 §3 and file-drop. A terminal may interpret substitutions even in double quotes.
pub(crate) fn terminal_path(path: &Path) -> bool {
    path.to_str().is_some_and(|s| {
        !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '$' | '"' | '`' | '!' | '\u{201c}'..='\u{201e}')
                || if std::path::MAIN_SEPARATOR == '\\' {
                    matches!(c, '%' | '\u{2018}'..='\u{201b}')
                } else {
                    c == '\\'
                }
        })
    })
}

pub(crate) fn with_paths(text: &str, images: &[Image]) -> String {
    let mut result = text.to_owned();
    for image in images {
        if !result.is_empty() {
            result.push(' ');
        }
        result.push('"');
        result.push_str(&image.path.to_string_lossy());
        result.push('"');
    }
    result
}

struct Complete {
    image: Image,
    last: [u8; 32],
    consumed: bool,
}
/// The most uploads remembered after their file was freed ([`Images::free`]), for a late repeat.
const REMEMBERED: usize = 256;
pub(crate) fn agent_folder(agent: &str) -> bool {
    agent
        .strip_prefix("agent-")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

// Do not reset a live folder's ACL on each upload. Its agent may already hold a read grant
// installed at launch (Windows). Only this node creates folders under its private data root.
pub(crate) fn private_folder(parent: &ConfinedDir, name: &str) -> io::Result<ConfinedDir> {
    let before = parent.entry(name.as_ref())?;
    let dir = parent.subdir(name.as_ref(), true)?;
    if before.is_none_or(|e| e.mode & 0o077 != 0) {
        dir.restrict_to_owner()?;
    }
    Ok(dir)
}

fn root(data: &Path) -> Result<ConfinedDir, Error> {
    Ok(private_folder(
        &ConfinedDir::open_root(data)?,
        "attachments",
    )?)
}

pub(crate) fn folder(data: &Path, agent: &str) -> Result<ConfinedDir, Error> {
    if !agent_folder(agent) {
        return Err(Error::Invalid);
    }
    Ok(private_folder(&root(data)?, agent)?)
}

/// t-11636 slice 5b: [`folder`] as it is now, made by nothing (`NotFound` when it is not there), for a look at what a launch grants.
pub(crate) fn existing_folder(data: &Path, agent: &str) -> Result<ConfinedDir, Error> {
    if !agent_folder(agent) {
        return Err(Error::Invalid);
    }
    Ok(ConfinedDir::open_root(data)?
        .subdir("attachments".as_ref(), false)?
        .subdir(agent.as_ref(), false)?)
}

pub(crate) struct Store {
    data: PathBuf,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
}

pub(crate) struct Slot {
    agent: String,
    data: PathBuf,
    pub(crate) run: Id,
    state: Mutex<SlotState>,
}

enum SlotState {
    Fresh,
    Open(Images),
    // Reject even an upload that already looked up this run when it ended.
    Closed,
}

impl Slot {
    // No bytes, original name, path, client MIME hint or prompt text in the local audit.
    pub(crate) fn audit(&self, action: &str, size: u64) {
        if !agent_folder(&self.agent) {
            return;
        }
        let path = self.data.join("attachments.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() >= 1024 * 1024) {
            let _ = std::fs::rename(&path, self.data.join("attachments.log.1"));
        }
        if let Ok(mut file) = agora_platform::open_append_owner_created(&path) {
            let line = format!(
                "{} {action} {} bytes={size}\n",
                crate::daemon::now_ms(),
                self.agent
            );
            let _ = file.write_all(line.as_bytes());
        }
    }

    pub(crate) fn with<T>(
        &self,
        f: impl FnOnce(&mut Images) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*guard, SlotState::Fresh) {
            *guard = SlotState::Open(Images::open(&self.data, &self.agent)?);
        }
        match &mut *guard {
            SlotState::Open(images) => f(images),
            _ => Err(Error::Invalid),
        }
    }
}

impl Store {
    pub(crate) fn new(data: PathBuf) -> Self {
        Self {
            data,
            slots: Mutex::default(),
        }
    }

    // Look up while the supervisor still holds this live run. File operations happen after releasing it.
    pub(crate) fn slot(&self, agent: &str, run: Id) -> Arc<Slot> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let slot = slots
            .entry(agent.to_owned())
            .or_insert_with(|| self.fresh(agent, run));
        if slot.run != run {
            *slot.state.lock().unwrap_or_else(|e| e.into_inner()) = SlotState::Closed;
            *slot = self.fresh(agent, run);
        }
        Arc::clone(slot)
    }

    fn fresh(&self, agent: &str, run: Id) -> Arc<Slot> {
        Arc::new(Slot {
            agent: agent.to_owned(),
            run,
            data: self.data.clone(),
            state: Mutex::new(SlotState::Fresh),
        })
    }

    pub(crate) fn ended(&self, agent: &str) {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = slots.remove(agent) {
            *slot.state.lock().unwrap_or_else(|e| e.into_inner()) = SlotState::Closed;
        }
        if let Err(Error::Io(e)) = Images::remove(&self.data, agent) {
            if e.kind() != io::ErrorKind::NotFound {
                crate::log_line!("attachment cleanup: {:?}", e.kind());
            }
        }
    }

    /// t-15494: the agent has the bytes of these files (its turn with them ended with its own answer): they go, and free their room.
    pub(crate) fn free(&self, agent: &str, files: &[PathBuf]) {
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            slots.get(agent).cloned()
        };
        let Some(slot) = slot else { return };
        let freed = slot.with(|s| {
            s.free(files);
            Ok(())
        });
        if freed.is_ok() {
            slot.audit("freed", 0);
        }
    }

    pub(crate) fn sweep(&self, keep: impl Fn(&str) -> bool) {
        let Ok(dir) = root(&self.data) else { return };
        let mut stale = Vec::new();
        let _ = dir.visit(|entry| {
            if let Some(id) = entry.name.to_str().filter(|s| agent_folder(s) && !keep(s)) {
                stale.push(id.to_owned());
            }
            ControlFlow::Continue(())
        });
        for id in stale {
            self.ended(&id);
        }
    }
}

struct Partial {
    total: u32,
    size: u64,
    meta: [u8; 32],
    last: [u8; 32],
    updated: std::time::Instant,
    next: u32,
    bytes: Vec<u8>,
}

pub(crate) struct Images {
    dir: ConfinedDir,
    complete: HashMap<Id, Complete>,
    /// The completed uploads whose file is gone, oldest first. They stay in `complete`, so a repeat is answered and writes nothing.
    freed: std::collections::VecDeque<Id>,
    held: usize,
    files: usize,
    pending: HashMap<Id, Partial>,
    buffered: usize,
    last_sweep: std::time::Instant,
}

impl Images {
    pub(crate) fn open(data: &Path, agent: &str) -> Result<Self, Error> {
        let dir = folder(data, agent)?;
        let mut held = 0u64;
        let mut files = 0;
        dir.visit(|entry| {
            files += 1;
            held = held.saturating_add(entry.len);
            if files > FILES || held > HELD as u64 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })?;
        if held > HELD as u64 {
            return Err(Error::TooLarge(32));
        }
        Ok(Self {
            dir,
            complete: HashMap::new(),
            freed: std::collections::VecDeque::new(),
            held: held as usize,
            files,
            pending: HashMap::new(),
            buffered: 0,
            last_sweep: std::time::Instant::now(),
        })
    }

    pub(crate) fn remove(data: &Path, agent: &str) -> Result<(), Error> {
        if !agent_folder(agent) {
            return Err(Error::Invalid);
        }
        root(data)?.remove_tree(agent.as_ref())?;
        Ok(())
    }

    pub(crate) fn resolve(&self, ids: &[Id]) -> Result<Vec<Image>, Error> {
        if ids.len() > PER_MESSAGE {
            return Err(Error::TooMany(PER_MESSAGE));
        }
        ids.iter()
            .enumerate()
            .map(|(i, id)| {
                let done = self.complete.get(id).ok_or(Error::Invalid)?;
                if done.consumed || ids[..i].contains(id) {
                    return Err(Error::Invalid);
                }
                let name = done.image.path.file_name().ok_or(Error::Invalid)?;
                let entry = self.dir.entry(name)?.ok_or(Error::Invalid)?;
                if entry.kind != EntryKind::File || entry.links != 1 {
                    return Err(Error::Invalid);
                }
                Ok(done.image.clone())
            })
            .collect()
    }
    /// The bytes of `image`, as this store wrote them.
    pub(crate) fn bytes(&self, image: &Image) -> Result<Vec<u8>, Error> {
        let name = image.path.file_name().ok_or(Error::Invalid)?;
        let mut bytes = Vec::new();
        self.dir
            .open_read(name)?
            .take(IMAGE as u64)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }
    pub(crate) fn consume(&mut self, ids: &[Id], consumed: bool) {
        for id in ids {
            if let Some(done) = self.complete.get_mut(id) {
                done.consumed = consumed;
            }
        }
    }

    /// Removes the files of `files` that a prompt was given, and gives their room back. One that cannot be removed keeps its room.
    fn free(&mut self, files: &[PathBuf]) {
        for (id, done) in &self.complete {
            if !done.consumed || self.freed.contains(id) || !files.contains(&done.image.path) {
                continue;
            }
            let Some(name) = done.image.path.file_name() else {
                continue;
            };
            match self.dir.remove_file(name) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    crate::log_line!("attachment cleanup: {:?}", e.kind());
                    continue;
                }
            }
            self.files = self.files.saturating_sub(1);
            self.held = self
                .held
                .saturating_sub(usize::try_from(done.image.size).unwrap_or(usize::MAX));
            self.freed.push_back(*id);
        }
        while self.freed.len() > REMEMBERED {
            if let Some(oldest) = self.freed.pop_front() {
                self.complete.remove(&oldest);
            }
        }
    }

    pub(crate) fn check_terminal_path(&self) -> Result<(), Error> {
        if !terminal_path(&self.dir.real_path()?) {
            return Err(Error::Field("path"));
        }
        Ok(())
    }

    pub(crate) fn chunk(&mut self, c: Chunk<'_>) -> Result<Option<Image>, Error> {
        // Take first: a broken continuation always abandons its partial buffer.
        let now = std::time::Instant::now();
        if self.pending.len() >= UPLOADS || self.last_sweep.elapsed().as_secs() >= 300 {
            self.pending
                .retain(|_, p| now.duration_since(p.updated).as_secs() < 300);
            self.buffered = self.pending.values().map(|p| p.bytes.len()).sum();
            self.last_sweep = now;
        }
        let old = self.pending.remove(&c.id);
        if let Some(part) = &old {
            self.buffered -= part.bytes.len();
        }
        if c.size > IMAGE as u64 || c.data.len() > CHUNK || c.total > 16 {
            return Err(Error::TooLarge(8));
        }
        if c.total == 0 {
            return Err(Error::Field("total"));
        }
        if c.index >= c.total {
            return Err(Error::Field("index"));
        }
        if c.size == 0 || c.size > u64::from(c.total) * CHUNK as u64 {
            return Err(Error::Field("size"));
        }
        if c.data.is_empty() {
            return Err(Error::Field("data"));
        }
        let fingerprint = c.fingerprint();
        if let Some(done) = self.complete.get(&c.id) {
            return if done.last == fingerprint {
                Ok(Some(done.image.clone()))
            } else {
                Err(Error::Field("index"))
            };
        }
        let mut image = old.unwrap_or_else(|| Partial {
            total: c.total,
            size: c.size,
            meta: c.metadata(),
            next: 0,
            bytes: Vec::new(),
            last: [0; 32],
            updated: now,
        });
        if image.next == c.index + 1 && image.last == fingerprint {
            self.buffered += image.bytes.len();
            self.pending.insert(c.id, image);
            return Ok(None);
        }
        if image.next != c.index {
            return Err(Error::Field("index"));
        }
        if image.total != c.total {
            return Err(Error::Field("total"));
        }
        if image.size != c.size {
            return Err(Error::Field("size"));
        }
        if image.meta != c.metadata() {
            return Err(Error::Field("mime"));
        }
        let received = image.bytes.len() + c.data.len();
        let remaining = (c.total - c.index - 1) as usize;
        if received + remaining > c.size as usize || received + remaining * CHUNK < c.size as usize
        {
            return Err(Error::Field("data"));
        }
        if self.files >= FILES {
            return Err(Error::TooMany(FILES));
        }
        if remaining != 0 && self.pending.len() >= UPLOADS {
            return Err(Error::TooMany(UPLOADS));
        }
        if self.held + self.buffered + image.bytes.len() + c.data.len() > HELD {
            return Err(Error::TooLarge(32));
        }
        image.bytes.extend_from_slice(c.data);
        image.next += 1;
        image.last = fingerprint;
        image.updated = now;
        if image.next < c.total {
            self.buffered += image.bytes.len();
            self.pending.insert(c.id, image);
            return Ok(None);
        }
        let (mime, ext) = format_of(&image.bytes)?;
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|_| io::Error::other("random"))?;
        let base = format!("{:032x}", u128::from_le_bytes(random));
        let name = format!("{base}.{ext}");
        let path = self.dir.real_path()?.join(&name);
        // The protocol path must round-trip without a lossy conversion.
        path.to_str().ok_or(Error::Invalid)?;
        let tmp = format!(".{base}.part");
        let mut file = self.dir.create_new(tmp.as_ref(), 0o600)?;
        let result = file
            .write_all(&image.bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| self.dir.rename_over(&file, tmp.as_ref(), name.as_ref()));
        if let Err(e) = result {
            let _ = self.dir.remove_owned(&file, tmp.as_ref());
            return Err(e.into());
        }

        self.files += 1;
        self.held += image.bytes.len();
        let image = Image {
            path,
            size: c.size,
            mime: mime.into(),
            digest: {
                let mut d = [0; 32];
                d.copy_from_slice(ring::digest::digest(&SHA256, &image.bytes).as_ref());
                d
            },
        };
        self.complete.insert(
            c.id,
            Complete {
                image: image.clone(),
                last: fingerprint,
                consumed: false,
            },
        );
        Ok(Some(image))
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const ID: Id = [1; 16];

    /// ADR-0199 Amendment A (review N2): the read-back's list of types is exactly what the sniffer decides, so a type added to one and
    /// not the other fails here instead of being dropped from a conversation on restart.
    #[test]
    fn the_read_back_types_are_exactly_the_sniffed_ones() {
        let samples: [&[u8]; 5] = [
            PNG,
            b"\xff\xd8\xff\xe0",
            b"GIF87a",
            b"GIF89a",
            b"RIFF\0\0\0\0WEBPVP8 ",
        ];
        let mut sniffed: Vec<&str> = samples.iter().map(|b| format_of(b).unwrap().0).collect();
        sniffed.dedup();
        assert_eq!(sniffed, TYPES);
        assert!(matches!(format_of(b"<svg"), Err(Error::Unsupported)));
    }

    fn data(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("attach-{}-{tag}", std::process::id()));
        fs::create_dir(&p).unwrap();
        p
    }

    #[test]
    fn terminal_paths_reject_substitutions() {
        assert!(terminal_path(Path::new("/test dir/file.png")));
        for path in ["a$var", "a!", "a\n", "a\"", "a”", "a`"] {
            assert!(!terminal_path(Path::new(path)));
        }
    }

    #[test]
    fn only_known_image_signatures_get_a_type() {
        for (start, ext) in [
            (PNG, "png"),
            (b"GIF87a", "gif"),
            (b"GIF89a", "gif"),
            (b"\xff\xd8\xff", "jpg"),
            (b"RIFF1234WEBP", "webp"),
        ] {
            assert_eq!(format_of(start).unwrap().1, ext);
            assert!(format_of(&start[..start.len() - 1]).is_err());
        }
        for bad in [
            b"<svg/>".as_slice(),
            b"RIFF1234WAVE",
            b"data:image/png",
            b"",
        ] {
            assert!(matches!(format_of(bad), Err(Error::Unsupported)));
        }
    }

    fn part(index: u32, data: &[u8]) -> Chunk<'_> {
        Chunk {
            id: ID,
            index,
            total: 2,
            size: PNG.len() as u64,
            mime: "image/jpeg",
            data,
        }
    }

    #[test]
    fn exact_retries_only_and_prompt_consumption() {
        let p = data("retry");
        let mut images = Images::open(&p, "agent-1").unwrap();
        for _ in 0..2 {
            assert_eq!(images.chunk(part(0, &PNG[..2])).unwrap(), None);
            assert!(images.resolve(&[ID]).is_err());
        }
        let image = images.chunk(part(1, &PNG[2..])).unwrap().unwrap();
        assert_eq!(image.mime, "image/png");
        let entry = images
            .dir
            .entry(image.path.file_name().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(entry.links, 1);
        #[cfg(unix)]
        {
            assert_eq!(entry.mode & 0o777, 0o600);
            let root = root(&p).unwrap();
            assert_eq!(
                root.entry("agent-1".as_ref()).unwrap().unwrap().mode & 0o777,
                0o700
            );
        }
        assert_eq!(fs::read(&image.path).unwrap(), PNG);
        assert_eq!(
            images.chunk(part(1, &PNG[2..])).unwrap(),
            Some(image.clone())
        );
        assert!(images.chunk(part(1, b"xxxxxx")).is_err());
        assert_eq!(images.held, PNG.len());
        assert!(images.resolve(&[ID, ID]).is_err());
        assert!(matches!(images.resolve(&[ID; 7]), Err(Error::TooMany(6))));
        assert_eq!(images.resolve(&[ID]).unwrap(), vec![image.clone()]);
        images.consume(&[ID], true);
        assert!(images.resolve(&[ID]).is_err());
        assert!(image.path.exists());
        drop(images);
        Images::remove(&p, "agent-1").unwrap();
        assert!(!image.path.exists());
        fs::remove_dir_all(p).unwrap();
    }

    /// t-15494: an image the agent has had goes and frees its room; one no prompt was given, or another turn's, stays; a late repeat of
    /// the freed one's upload is answered as done and writes nothing, and its id sends nothing again.
    #[test]
    fn a_read_image_frees_its_room_and_a_late_repeat_writes_nothing() {
        let p = data("freed");
        let mut images = Images::open(&p, "agent-1").unwrap();
        let whole = |id| Chunk {
            id,
            total: 1,
            ..part(0, PNG)
        };
        let [read, waiting, other] =
            [[1; 16], [2; 16], [3; 16]].map(|id| images.chunk(whole(id)).unwrap().unwrap());
        images.consume(&[[1; 16], [3; 16]], true);
        images.free(&[read.path.clone(), waiting.path.clone()]);
        assert!(!read.path.exists() && waiting.path.exists() && other.path.exists());
        assert_eq!((images.files, images.held), (2, 2 * PNG.len()));
        assert_eq!(images.chunk(whole([1; 16])).unwrap(), Some(read.clone()));
        assert!(!read.path.exists());
        assert!(images.resolve(&[[1; 16]]).is_err());
        images.free(std::slice::from_ref(&read.path));
        assert_eq!((images.files, images.held), (2, 2 * PNG.len()));
        // At the 64 files an agent may hold, a new one is refused until a read one went; after a restart, what cannot be told stays.
        let at = |n: u128| (n + 100).to_le_bytes();
        let full: Vec<_> = (0..62)
            .map(|n| images.chunk(whole(at(n))).unwrap().unwrap())
            .collect();
        assert!(matches!(
            images.chunk(whole(at(62))),
            Err(Error::TooMany(64))
        ));
        images.consume(&[at(0)], true);
        images.free(std::slice::from_ref(&full[0].path));
        let last = images.chunk(whole(at(62))).unwrap().unwrap();
        drop(images);
        let mut images = Images::open(&p, "agent-1").unwrap();
        images.free(std::slice::from_ref(&last.path));
        assert!(last.path.exists());
        assert_eq!(images.files, 64);
        for path in full[1..].iter().map(|i| &i.path).chain([&last.path]) {
            fs::remove_file(path).unwrap();
        }
        drop(images);
        let mut images = Images::open(&p, "agent-1").unwrap();
        // Far more than those 64 go through one after another; what is remembered of them stays bounded.
        for n in 0..=REMEMBERED as u128 {
            let id = (n + 1000).to_le_bytes();
            let image = images.chunk(whole(id)).unwrap().unwrap();
            images.consume(&[id], true);
            images.free(&[image.path]);
        }
        assert_eq!((images.files, images.held), (2, 2 * PNG.len()));
        assert_eq!(images.freed.len(), REMEMBERED);
        assert_eq!(images.complete.len(), REMEMBERED);
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn upload_faults_name_the_field() {
        let p = data("fields");
        let mut images = Images::open(&p, "agent-1").unwrap();
        for (c, field) in [
            (
                Chunk {
                    total: 0,
                    ..part(0, PNG)
                },
                "total",
            ),
            (
                Chunk {
                    size: CHUNK as u64 + 1,
                    total: 1,
                    ..part(0, PNG)
                },
                "size",
            ),
            (part(2, PNG), "index"),
            (part(0, b""), "data"),
        ] {
            assert!(matches!(images.chunk(c),Err(Error::Field(f)) if f==field));
        }
        for (c, field) in [
            (
                Chunk {
                    total: 3,
                    ..part(1, &PNG[2..])
                },
                "total",
            ),
            (
                Chunk {
                    size: 7,
                    ..part(1, &PNG[2..])
                },
                "size",
            ),
            (
                Chunk {
                    mime: "other",
                    ..part(1, &PNG[2..])
                },
                "mime",
            ),
            (part(1, b"x"), "data"),
        ] {
            images.chunk(part(0, &PNG[..2])).unwrap();
            assert!(matches!(images.chunk(c),Err(Error::Field(f)) if f==field));
            assert_eq!(images.buffered, 0);
        }
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn invalid_continuations_cancel_without_a_file() {
        let p = data("cancel");
        let mut images = Images::open(&p, "agent-1").unwrap();
        for bad in [
            part(0, b"xx"),
            part(1, b"x"),
            part(1, PNG),
            Chunk {
                mime: "other",
                ..part(1, &PNG[2..])
            },
            Chunk {
                size: 9,
                ..part(1, &PNG[2..])
            },
            Chunk {
                total: 3,
                ..part(1, &PNG[2..])
            },
        ] {
            images.chunk(part(0, &PNG[..2])).unwrap();
            assert!(matches!(images.chunk(bad), Err(Error::Field(_))));
            assert!(images.chunk(part(1, &PNG[2..])).is_err());
        }
        assert!(matches!(
            images.chunk(Chunk {
                total: 1,
                ..part(0, b"<svg/>  ")
            }),
            Err(Error::Unsupported)
        ));
        assert_eq!(
            fs::read_dir(images.dir.real_path().unwrap())
                .unwrap()
                .count(),
            0
        );
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn four_full_images_fill_the_budget_even_after_reopening_the_folder() {
        let p = data("full");
        let mut bytes = vec![0; CHUNK];
        bytes[..PNG.len()].copy_from_slice(PNG);
        let mut images = Images::open(&p, "agent-1").unwrap();
        for n in 1..=4 {
            for index in 0..16 {
                let result = images
                    .chunk(Chunk {
                        id: [n; 16],
                        total: 16,
                        index,
                        size: IMAGE as u64,
                        mime: "",
                        data: &bytes,
                    })
                    .unwrap();
                assert_eq!(result.is_some(), index == 15);
            }
        }
        assert_eq!(images.held, HELD);
        drop(images);
        let mut images = Images::open(&p, "agent-1").unwrap();
        assert_eq!(images.held, HELD);
        assert!(matches!(
            images.chunk(Chunk {
                total: 1,
                ..part(0, PNG)
            }),
            Err(Error::TooLarge(32))
        ));
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn six_images_are_reserved_as_one_message_and_can_be_released_on_refusal() {
        let p = data("six");
        let store = Store::new(p.clone());
        let slot = store.slot("agent-1", [1; 16]);
        let ids: Vec<_> = (1..=6).map(|i| [i; 16]).collect();
        slot.with(|s| {
            for &id in &ids {
                s.chunk(Chunk {
                    id,
                    total: 1,
                    ..part(0, PNG)
                })?;
            }
            let images = s.resolve(&ids)?;
            assert_eq!(images.len(), 6);
            assert!(images
                .iter()
                .all(|i| i.path.is_absolute() && i.mime == "image/png"));
            s.consume(&ids, true);
            assert!(s.resolve(&ids).is_err());
            s.consume(&ids, false);
            assert_eq!(s.resolve(&ids)?, images);
            Ok(())
        })
        .unwrap();
        assert!(store
            .slot("agent-2", [1; 16])
            .with(|s| s.resolve(&ids))
            .is_err());
        assert!(store
            .slot("agent-1", [2; 16])
            .with(|s| s.resolve(&ids))
            .is_err());
        assert!(slot.with(|s| s.resolve(&ids)).is_err());
        drop(store);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn tiny_images_and_partial_uploads_have_separate_count_bounds() {
        let p = data("counts");
        let mut images = Images::open(&p, "agent-1").unwrap();
        let start = |i| Chunk {
            id: [i; 16],
            ..part(0, &PNG[..1])
        };
        for id in 1..=16 {
            images.chunk(start(id)).unwrap();
        }
        assert!(matches!(images.chunk(start(17)), Err(Error::TooMany(16))));
        assert_eq!(
            fs::read_dir(images.dir.real_path().unwrap())
                .unwrap()
                .count(),
            0
        );
        images.chunk(part(1, &PNG[1..])).unwrap();
        images.chunk(start(17)).unwrap();
        images.pending.get_mut(&[17; 16]).unwrap().updated -= std::time::Duration::from_secs(301);
        images.chunk(start(18)).unwrap();
        assert_eq!(images.pending.len(), 16);
        let full = |i| Chunk {
            id: [i; 16],
            total: 1,
            ..part(0, PNG)
        };
        for id in 19..=81 {
            images.chunk(full(id)).unwrap();
        }
        assert_eq!(images.files, 64);
        assert!(matches!(images.chunk(full(82)), Err(Error::TooMany(64))));
        assert!(
            images.chunk(full(81)).unwrap().is_some(),
            "retry at the bound"
        );
        drop(images);
        let mut reopened = Images::open(&p, "agent-1").unwrap();
        assert!(matches!(reopened.chunk(full(82)), Err(Error::TooMany(64))));
        assert_eq!(
            fs::read_dir(reopened.dir.real_path().unwrap())
                .unwrap()
                .count(),
            64
        );
        drop(reopened);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn a_terminal_folder_that_cannot_be_quoted_is_refused_before_writing() {
        let p = data("dollar$");
        let images = Images::open(&p, "agent-1").unwrap();
        assert!(matches!(
            images.check_terminal_path(),
            Err(Error::Field("path"))
        ));
        assert_eq!(
            fs::read_dir(images.dir.real_path().unwrap())
                .unwrap()
                .count(),
            0
        );
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn budgets() {
        let p = data("limits");
        let mut images = Images::open(&p, "agent-1").unwrap();
        for bad in [
            Chunk {
                total: 17,
                ..part(0, PNG)
            },
            Chunk {
                size: IMAGE as u64 + 1,
                ..part(0, PNG)
            },
            part(0, &vec![0; CHUNK + 1]),
        ] {
            assert!(matches!(images.chunk(bad), Err(Error::TooLarge(8))));
        }
        images.held = HELD - PNG.len();
        images.chunk(part(0, &PNG[..2])).unwrap();
        assert!(matches!(
            images.chunk(Chunk {
                id: [3; 16],
                total: 1,
                ..part(0, PNG)
            }),
            Err(Error::TooLarge(32))
        ));
        images.chunk(part(1, &PNG[2..])).unwrap();
        assert_eq!(images.held, HELD);
        drop(images);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn no_path_from_the_client_and_no_following_directory_links() {
        let p = data("names");
        for bad in [
            "",
            "..",
            "agent-../x",
            "agent-1/../agent-2",
            "/tmp",
            "agent-",
        ] {
            assert!(Images::open(&p, bad).is_err());
            assert!(Images::remove(&p, bad).is_err());
        }
        let outside = p.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();
        let root = root(&p).unwrap();
        if agora_platform::link_dir(&outside, &root.real_path().unwrap().join("agent-1")).is_ok() {
            assert!(Images::open(&p, "agent-1").is_err());
            Images::remove(&p, "agent-1").unwrap();
            assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        }
        drop(root);
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
#[test]
#[allow(clippy::unwrap_used)]
fn sweep_keeps_live_agents_and_ending_invalidates_old_uploads() {
    let p = std::env::temp_dir().join(format!("attach-sweep-{}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    let store = Store::new(p.clone());
    let slot = store.slot("agent-1", [1; 16]);
    let c = || Chunk {
        id: [3; 16],
        total: 1,
        size: 6,
        index: 0,
        mime: "",
        data: b"GIF89a",
    };
    let image = slot.with(|s| s.chunk(c())).unwrap().unwrap();
    let stale = folder(&p, "agent-2").unwrap().real_path().unwrap();
    store.sweep(|id| id == "agent-1");
    assert!(image.path.exists());
    assert!(!stale.exists());
    store.ended("agent-1");
    assert!(slot.with(|s| s.chunk(c())).is_err());
    assert!(!image.path.exists());
    std::fs::remove_dir_all(p).unwrap();
}
