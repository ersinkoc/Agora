//! ADR-0087: the one program an agent release names (`cmd`), taken out of a `.tar.gz` by a reader that trusts nothing in it.
//!
//! Only that one entry is written, and only as a plain file. The reader does not unpack the archive: nothing else in it is created,
//! linked or given its mode. The whole archive is refused when any entry names an absolute path, a `..` or anything but plain names
//! (a crafted archive that a careless unpacker would let out of its folder), and when the named entry is a link, a folder or any
//! other kind, appears twice, or is larger than the limit. What is read is bounded too: the inflated bytes walked and the entries
//! counted, so an archive that inflates without end (a "bomb") is stopped, not followed.

use std::io::{self, Read, Write};
use std::path::{Component, Path};

/// At most this many entries are looked at.
pub const MAX_ENTRIES: u64 = 100_000;
/// At most this many inflated bytes are walked through, the program's included (four times the largest download).
pub const MAX_INFLATED_BYTES: u64 = 4 * crate::agent_install::MAX_DOWNLOAD_BYTES;

/// Why an archive was refused. Each is a stable word for `agent.install.unsupported_format`'s detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    /// Not a gzip stream, or a tar entry that cannot be read.
    Unreadable,
    /// An entry's path is absolute, has `..`, `.` or a prefix, or is not UTF-8.
    UnsafePath,
    /// The named program is not in the archive.
    Missing,
    /// The named program is a link, a folder or a special file, not a plain file.
    NotAFile,
    /// The named program appears more than once.
    Duplicate,
    /// The named program is larger than the limit given.
    TooLarge,
    /// More entries or more inflated bytes than this reader walks through.
    TooMuch,
    /// Writing the program failed.
    Write(io::ErrorKind),
    /// ADR-0142 Amendment C: a regular file under a tree's root that the list does not name (what the vendor added after the review).
    Unlisted,
    /// ADR-0142 Amendment C: the tree's listed file at this index is not in the archive.
    FileMissing(usize),
    /// ADR-0142 Amendment C: a listed file whose mode in the archive asks for setuid or setgid. The written mode comes from the list
    /// alone, so it never would be; such an archive is refused all the same.
    UnsafeMode,
}

impl ArchiveError {
    /// The stable detail word.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Unreadable => "archive_unreadable",
            Self::UnsafePath => "archive_unsafe_path",
            Self::Missing => "archive_program_missing",
            Self::NotAFile => "archive_not_a_file",
            Self::Duplicate => "archive_duplicate",
            Self::TooLarge => "archive_too_large",
            Self::TooMuch => "archive_too_much",
            Self::Write(_) => "archive_write",
            Self::Unlisted => "archive_unlisted",
            Self::FileMissing(_) => "archive_program_missing",
            Self::UnsafeMode => "archive_unsafe_mode",
        }
    }

    /// ADR-0142 Amendment C: the listed file a tree misses, by its index in the list.
    pub fn file_index(&self) -> Option<usize> {
        match self {
            Self::FileMissing(i) => Some(*i),
            _ => None,
        }
    }
}

/// ADR-0142 Amendment C: where [`extract_tree`] writes a tree's files. Each call makes one new file (its folders made as needed), at
/// `parts` below the tree's own folder, as a program when `exec`; nothing is ever overwritten or followed.
pub trait TreeSink {
    fn create(&mut self, parts: &[&str], exec: bool) -> io::Result<Box<dyn Write + '_>>;
}

/// ADR-0142 Amendment C: writes every file `files` names (paths relative to `root`, `/`-separated, in the list's plain form) of the
/// gzip-compressed tar `archive` through `sink`, in one pass, each at most `max_file` bytes. Every whole-archive check of
/// [`extract_program`] holds (no unsafe path, no link out, the entry and inflated bounds), and also: no device, FIFO or other special
/// entry anywhere; under `root` every entry but a folder is listed ([`ArchiveError::Unlisted`]); a listed file is a plain file
/// ([`ArchiveError::NotAFile`]) that appears once ([`ArchiveError::Duplicate`]) and is present ([`ArchiveError::FileMissing`]). On
/// any refusal what `sink` wrote must be thrown away whole by the caller. Returns the bytes written.
pub fn extract_tree(
    archive: impl Read,
    root: &str,
    files: &[(&str, bool)],
    sink: &mut impl TreeSink,
    max_file: u64,
) -> Result<u64, ArchiveError> {
    let split = |p: &str| -> Option<Vec<String>> {
        let parts: Vec<String> = p
            .split('/')
            .filter(|x| !x.is_empty() && *x != ".")
            .map(str::to_string)
            .collect();
        (!parts.iter().any(|x| x == "..")).then_some(parts)
    };
    let root = split(root).ok_or(ArchiveError::UnsafePath)?;
    let mut wanted = Vec::with_capacity(files.len());
    for (path, exec) in files {
        let parts = split(path)
            .filter(|p| !p.is_empty())
            .ok_or(ArchiveError::UnsafePath)?;
        wanted.push((parts, *exec));
    }
    let over = std::rc::Rc::new(std::cell::Cell::new(false));
    let inflated = Bounded {
        inner: flate2::read::GzDecoder::new(archive),
        left: MAX_INFLATED_BYTES,
        over: std::rc::Rc::clone(&over),
    };
    let result = walk_tree(inflated, &root, &wanted, sink, max_file);
    if over.get() {
        return Err(ArchiveError::TooMuch);
    }
    result
}

fn walk_tree(
    inflated: impl Read,
    root: &[String],
    wanted: &[(Vec<String>, bool)],
    sink: &mut impl TreeSink,
    max_file: u64,
) -> Result<u64, ArchiveError> {
    let mut tar = tar::Archive::new(inflated);
    let mut done = vec![false; wanted.len()];
    let mut total = 0u64;
    let mut count = 0u64;
    let entries = tar.entries().map_err(|_| ArchiveError::Unreadable)?;
    for entry in entries {
        count += 1;
        if count > MAX_ENTRIES {
            return Err(ArchiveError::TooMuch);
        }
        let mut entry = entry.map_err(|_| ArchiveError::Unreadable)?;
        let path = entry
            .path()
            .map_err(|_| ArchiveError::UnsafePath)?
            .into_owned();
        let parts = plain_parts(&path).ok_or(ArchiveError::UnsafePath)?;
        let kind = entry.header().entry_type();
        if let Some(target) = entry.link_name().map_err(|_| ArchiveError::UnsafePath)? {
            let from = match kind {
                tar::EntryType::Link => 0,
                _ => parts.len() - 1,
            };
            if !inside(from, &target) {
                return Err(ArchiveError::UnsafePath);
            }
        }
        // A device, a FIFO or any other special entry is refused wherever it is: an agent's release has no use for one.
        if matches!(
            kind,
            tar::EntryType::Char | tar::EntryType::Block | tar::EntryType::Fifo
        ) {
            return Err(ArchiveError::NotAFile);
        }
        let under =
            parts.len() > root.len() && parts.iter().zip(root).all(|(a, b)| *a == b.as_str());
        if !under {
            continue;
        }
        let rel = &parts[root.len()..];
        let Some(i) = wanted
            .iter()
            .position(|(w, _)| w.iter().map(String::as_str).eq(rel.iter().copied()))
        else {
            if kind == tar::EntryType::Directory {
                continue;
            }
            return Err(ArchiveError::Unlisted);
        };
        if done[i] {
            return Err(ArchiveError::Duplicate);
        }
        if kind != tar::EntryType::Regular && kind != tar::EntryType::Continuous {
            return Err(ArchiveError::NotAFile);
        }
        if entry
            .header()
            .mode()
            .map_err(|_| ArchiveError::Unreadable)?
            & 0o6000
            != 0
        {
            return Err(ArchiveError::UnsafeMode);
        }
        let size = entry
            .header()
            .size()
            .map_err(|_| ArchiveError::Unreadable)?;
        if size > max_file {
            return Err(ArchiveError::TooLarge);
        }
        let mut out = sink
            .create(rel, wanted[i].1)
            .map_err(|e| ArchiveError::Write(e.kind()))?;
        let mut limited = (&mut entry).take(max_file.saturating_add(1));
        let n = copy(&mut limited, &mut out)?;
        out.flush().map_err(|e| ArchiveError::Write(e.kind()))?;
        if n > max_file {
            return Err(ArchiveError::TooLarge);
        }
        done[i] = true;
        total += n;
    }
    match done.iter().position(|d| !d) {
        Some(i) => Err(ArchiveError::FileMissing(i)),
        None => Ok(total),
    }
}

/// Whether `url` names a `.tar.gz` (or `.tgz`) by its path's ending, query and fragment left out.
pub fn is_tar_gz(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    path.ends_with(".tar.gz") || path.ends_with(".tgz")
}

/// The plain names of a relative path (a leading `./`, as `tar -C dir .` writes, is no name), or `None` when it is absolute or has
/// `..`, a root or a prefix (or is empty).
fn plain_parts(path: &Path) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(n) => parts.push(n.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then_some(parts)
}

/// Writes the one plain file `cmd` (a relative path, `/`-separated; `./name`, as the signed lists write it, is `name`) of the
/// gzip-compressed tar `archive` to `out`, at most
/// `max_program` bytes of it. Every entry is checked before the walk ends (see the module docs); on any refusal what was written
/// to `out` must be thrown away by the caller.
pub fn extract_program(
    archive: impl Read,
    cmd: &str,
    out: &mut impl Write,
    max_program: u64,
) -> Result<u64, ArchiveError> {
    let wanted: Vec<&str> = cmd
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if wanted.is_empty() || wanted.contains(&"..") {
        return Err(ArchiveError::UnsafePath);
    }
    // Seen after any error, however the tar reader wraps it.
    let over = std::rc::Rc::new(std::cell::Cell::new(false));
    let inflated = Bounded {
        inner: flate2::read::GzDecoder::new(archive),
        left: MAX_INFLATED_BYTES,
        over: std::rc::Rc::clone(&over),
    };
    let result = walk(inflated, &wanted, out, max_program);
    if over.get() {
        return Err(ArchiveError::TooMuch);
    }
    result
}

fn walk(
    inflated: impl Read,
    wanted: &[&str],
    out: &mut impl Write,
    max_program: u64,
) -> Result<u64, ArchiveError> {
    let mut tar = tar::Archive::new(inflated);
    let mut written = None;
    let mut count = 0u64;
    let entries = tar.entries().map_err(|_| ArchiveError::Unreadable)?;
    for entry in entries {
        count += 1;
        if count > MAX_ENTRIES {
            return Err(ArchiveError::TooMuch);
        }
        let mut entry = entry.map_err(|_| ArchiveError::Unreadable)?;
        let path = entry
            .path()
            .map_err(|_| ArchiveError::UnsafePath)?
            .into_owned();
        let parts = plain_parts(&path).ok_or(ArchiveError::UnsafePath)?;
        // A link's target is checked like a path: an archive with a link out of its folder is a crafted one, named or not. A
        // symbolic link's target is read from the link's own folder, a hard link's from the archive's top.
        if let Some(target) = entry.link_name().map_err(|_| ArchiveError::UnsafePath)? {
            let from = match entry.header().entry_type() {
                tar::EntryType::Link => 0,
                _ => parts.len() - 1,
            };
            if !inside(from, &target) {
                return Err(ArchiveError::UnsafePath);
            }
        }
        if parts.as_slice() != wanted {
            continue;
        }
        if written.is_some() {
            return Err(ArchiveError::Duplicate);
        }
        if entry.header().entry_type() != tar::EntryType::Regular
            && entry.header().entry_type() != tar::EntryType::Continuous
        {
            return Err(ArchiveError::NotAFile);
        }
        let size = entry
            .header()
            .size()
            .map_err(|_| ArchiveError::Unreadable)?;
        if size > max_program {
            return Err(ArchiveError::TooLarge);
        }
        let mut limited = (&mut entry).take(max_program.saturating_add(1));
        let n = copy(&mut limited, out)?;
        if n > max_program {
            return Err(ArchiveError::TooLarge);
        }
        written = Some(n);
    }
    written.ok_or(ArchiveError::Missing)
}

/// Whether `target` (which may hold `..`), read from a folder `depth` levels below the archive's top, stays inside the archive.
fn inside(depth: usize, target: &Path) -> bool {
    let mut depth = depth as i64;
    if target.as_os_str().is_empty() {
        return false;
    }
    for c in target.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

fn copy(from: &mut impl Read, to: &mut impl Write) -> Result<u64, ArchiveError> {
    let mut buf = [0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = match from.read(&mut buf) {
            Ok(0) => return Ok(n),
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ArchiveError::Unreadable),
        };
        to.write_all(&buf[..k])
            .map_err(|e| ArchiveError::Write(e.kind()))?;
        n += k as u64;
    }
}

/// A reader that fails once more than `left` bytes came through it, and says so in `over`.
struct Bounded<R> {
    inner: R,
    left: u64,
    over: std::rc::Rc<std::cell::Cell<bool>>,
}

impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.over.get() {
            return Err(io::Error::other("inflated limit"));
        }
        let n = self.inner.read(buf)?;
        if n as u64 > self.left {
            self.over.set(true);
            return Err(io::Error::other("inflated limit"));
        }
        self.left -= n as u64;
        Ok(n)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;

    /// One entry of a crafted archive: its raw name (written into the header as it is, so `..` and `/abs` get through), its type,
    /// its link target and its content.
    struct E<'a> {
        name: &'a str,
        kind: tar::EntryType,
        link: &'a str,
        data: &'a [u8],
    }

    fn file<'a>(name: &'a str, data: &'a [u8]) -> E<'a> {
        E {
            name,
            kind: tar::EntryType::Regular,
            link: "",
            data,
        }
    }

    /// A `.tar.gz` holding `entries`, with names and link targets put in the header's bytes directly (the builder refuses `..`).
    fn tar_gz(entries: &[E<'_>]) -> Vec<u8> {
        let mut raw = Vec::new();
        for e in entries {
            let mut h = tar::Header::new_old();
            {
                let old = h.as_old_mut();
                old.name[..e.name.len()].copy_from_slice(e.name.as_bytes());
                old.linkname[..e.link.len()].copy_from_slice(e.link.as_bytes());
            }
            h.set_entry_type(e.kind);
            h.set_mode(0o755);
            h.set_size(e.data.len() as u64);
            h.set_cksum();
            raw.extend_from_slice(h.as_bytes());
            raw.extend_from_slice(e.data);
            raw.resize(raw.len().div_ceil(512) * 512, 0);
        }
        raw.extend_from_slice(&[0u8; 1024]);
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(&raw).unwrap();
        gz.finish().unwrap()
    }

    fn take(archive: &[u8], cmd: &str, max: u64) -> Result<Vec<u8>, ArchiveError> {
        let mut out = Vec::new();
        extract_program(archive, cmd, &mut out, max).map(|_| out)
    }

    #[test]
    fn the_named_program_is_written_and_nothing_else() {
        let a = tar_gz(&[
            file("README.md", b"read me"),
            E {
                name: "pkg/",
                kind: tar::EntryType::Directory,
                link: "",
                data: b"",
            },
            file("pkg/bin/agent", b"#!/bin/sh\necho agent 1.0\n"),
            E {
                name: "pkg/agent-link",
                kind: tar::EntryType::Symlink,
                link: "bin/agent",
                data: b"",
            },
        ]);
        assert_eq!(
            take(&a, "pkg/bin/agent", 1024).unwrap(),
            b"#!/bin/sh\necho agent 1.0\n"
        );
        // A leading or doubled `/` in `cmd` names the same entry.
        assert!(take(&a, "pkg//bin/agent", 1024).is_ok());
        assert_eq!(take(&a, "pkg/bin/other", 1024), Err(ArchiveError::Missing));
        assert_eq!(take(&a, "README", 1024), Err(ArchiveError::Missing));
    }

    #[test]
    fn a_path_out_of_the_folder_anywhere_refuses_the_archive() {
        for bad in ["../agent", "pkg/../../agent", "/etc/agent", "./../agent"] {
            let a = tar_gz(&[file(bad, b"x"), file("agent", b"ok")]);
            assert_eq!(
                take(&a, "agent", 1024),
                Err(ArchiveError::UnsafePath),
                "{bad}"
            );
        }
        assert_eq!(
            take(&tar_gz(&[file("agent", b"ok")]), "../agent", 1024),
            Err(ArchiveError::UnsafePath)
        );
        // `tar -C dir .` writes `./` in front of every name: that is the same file.
        assert_eq!(
            take(&tar_gz(&[file("./pkg/agent", b"ok")]), "pkg/agent", 1024).unwrap(),
            b"ok"
        );
    }

    /// The signed lists write the program as `./name`: the same file as `name`, as in an entry's own name. Nothing else is let in.
    #[test]
    fn a_dot_folder_in_the_wanted_path_is_no_name() {
        for (entry, cmd) in [
            ("agent", "./agent"),
            ("./agent", "agent"),
            ("./agent", "./agent"),
            ("a/b", "a/./b"),
            ("a/./b", "./a/b"),
        ] {
            assert_eq!(
                take(&tar_gz(&[file(entry, b"ok")]), cmd, 1024).as_deref(),
                Ok(&b"ok"[..]),
                "{entry} as {cmd}"
            );
        }
        for bad in ["./../agent", "a/./../agent", "..", ".", "./", ""] {
            assert_eq!(
                take(&tar_gz(&[file("agent", b"ok")]), bad, 1024),
                Err(ArchiveError::UnsafePath),
                "{bad}"
            );
        }
        // Two spellings of one file leave it open which is meant.
        for other in ["./agent", ".//agent"] {
            assert_eq!(
                take(
                    &tar_gz(&[file("agent", b"good"), file(other, b"evil")]),
                    "./agent",
                    1024
                ),
                Err(ArchiveError::Duplicate),
                "{other}"
            );
        }
        // A backslash is no separator here.
        assert_eq!(
            take(&tar_gz(&[file("a/b", b"ok")]), ".\\a\\b", 1024),
            Err(ArchiveError::Missing)
        );
    }

    #[test]
    fn links_are_never_the_program_and_never_point_out() {
        for kind in [tar::EntryType::Symlink, tar::EntryType::Link] {
            // The named program as a link to something inside.
            let a = tar_gz(&[
                file("real", b"x"),
                E {
                    name: "agent",
                    kind,
                    link: "real",
                    data: b"",
                },
            ]);
            assert_eq!(
                take(&a, "agent", 1024),
                Err(ArchiveError::NotAFile),
                "{kind:?}"
            );
            // Any link that leads out of the folder, even one not named.
            for target in ["/etc/passwd", "../../outside", "a/../../../x"] {
                let a = tar_gz(&[
                    E {
                        name: "dir/l",
                        kind,
                        link: target,
                        data: b"",
                    },
                    file("agent", b"ok"),
                ]);
                assert_eq!(
                    take(&a, "agent", 1024),
                    Err(ArchiveError::UnsafePath),
                    "{target}"
                );
            }
        }
        let folder = tar_gz(&[E {
            name: "agent",
            kind: tar::EntryType::Directory,
            link: "",
            data: b"",
        }]);
        assert_eq!(take(&folder, "agent", 1024), Err(ArchiveError::NotAFile));
    }

    #[test]
    fn a_second_entry_of_the_same_name_is_refused() {
        let a = tar_gz(&[file("agent", b"good"), file("agent", b"evil")]);
        assert_eq!(take(&a, "agent", 1024), Err(ArchiveError::Duplicate));
    }

    #[test]
    fn sizes_are_bounded_for_the_program_and_for_the_walk() {
        let a = tar_gz(&[file("agent", &[7u8; 2000])]);
        assert_eq!(take(&a, "agent", 1999), Err(ArchiveError::TooLarge));
        assert_eq!(take(&a, "agent", 2000).unwrap().len(), 2000);
        // An inflated stream larger than the walk's bound stops with `TooMuch`, not after inflating it all.
        let over = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut r = Bounded {
            inner: io::repeat(0).take(10_000),
            left: 4096,
            over: std::rc::Rc::clone(&over),
        };
        let mut sink = Vec::new();
        assert_eq!(copy(&mut r, &mut sink), Err(ArchiveError::Unreadable));
        assert!(over.get(), "the bound saw it");
        assert!(sink.len() <= 4096);
    }

    #[test]
    fn what_is_not_a_tar_gz_is_unreadable() {
        assert_eq!(
            take(b"not gzip at all", "agent", 10),
            Err(ArchiveError::Unreadable)
        );
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(b"gzip, but no tar inside it, only these words")
            .unwrap();
        let a = gz.finish().unwrap();
        assert!(matches!(
            take(&a, "agent", 10),
            Err(ArchiveError::Unreadable | ArchiveError::Missing)
        ));
    }

    /// One file's bytes, shared between the sink and its writer.
    type Bytes = std::rc::Rc<std::cell::RefCell<Vec<u8>>>;

    /// A tree written in memory: each file's parts, exec flag and bytes, in the order written.
    #[derive(Default)]
    struct Mem(Vec<(String, bool, Bytes)>);

    struct Into(Bytes);

    impl Write for Into {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl TreeSink for Mem {
        fn create(&mut self, parts: &[&str], exec: bool) -> io::Result<Box<dyn Write + '_>> {
            let data = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            self.0
                .push((parts.join("/"), exec, std::rc::Rc::clone(&data)));
            Ok(Box::new(Into(data)))
        }
    }

    fn tree(
        archive: &[u8],
        files: &[(&str, bool)],
        max: u64,
    ) -> Result<Vec<(String, bool, Vec<u8>)>, ArchiveError> {
        let mut sink = Mem::default();
        extract_tree(archive, "pkg/vendor", files, &mut sink, max)?;
        Ok(sink
            .0
            .into_iter()
            .map(|(p, x, d)| (p, x, d.borrow().clone()))
            .collect())
    }

    fn dir(name: &str) -> E<'_> {
        E {
            name,
            kind: tar::EntryType::Directory,
            link: "",
            data: b"",
        }
    }

    const LISTED: &[(&str, bool)] = &[
        ("bin/codex", true),
        ("rg", true),
        ("codex-package.json", false),
    ];

    fn codex_like<'a>(extra: Vec<E<'a>>) -> Vec<u8> {
        let mut entries = vec![
            file("pkg/README.md", b"outside the root: never written"),
            dir("pkg/vendor/"),
            dir("pkg/vendor/bin/"),
            file("pkg/vendor/bin/codex", b"codex"),
            file("pkg/vendor/rg", b"rg"),
            file("pkg/vendor/codex-package.json", b"{}"),
        ];
        entries.extend(extra);
        tar_gz(&entries)
    }

    /// ADR-0142 Amendment C: every listed file under the root is written, with its exec flag, and nothing outside the root.
    #[test]
    fn a_tree_writes_its_listed_files_and_nothing_else() {
        let got = tree(&codex_like(vec![]), LISTED, 1024).unwrap();
        assert_eq!(
            got,
            [
                ("bin/codex".to_string(), true, b"codex".to_vec()),
                ("rg".to_string(), true, b"rg".to_vec()),
                ("codex-package.json".to_string(), false, b"{}".to_vec()),
            ]
        );
        // `./` in front of every name is the same tree.
        let dotted = tar_gz(&[
            file("./pkg/vendor/bin/codex", b"codex"),
            file("./pkg/vendor/rg", b"rg"),
            file("./pkg/vendor/codex-package.json", b"{}"),
        ]);
        assert_eq!(tree(&dotted, LISTED, 1024).unwrap().len(), 3);
    }

    /// A file under the root the list does not name refuses the tree (what a vendor added after the review), as does a link or any
    /// other entry there; a folder there is fine.
    #[test]
    fn an_unlisted_entry_under_the_root_refuses_the_tree() {
        assert_eq!(
            tree(
                &codex_like(vec![file("pkg/vendor/extra.so", b"x")]),
                LISTED,
                1024
            ),
            Err(ArchiveError::Unlisted)
        );
        for kind in [tar::EntryType::Symlink, tar::EntryType::Link] {
            let link = E {
                name: "pkg/vendor/bin/alias",
                kind,
                link: "pkg/vendor/rg",
                data: b"",
            };
            assert_eq!(
                tree(&codex_like(vec![link]), LISTED, 1024),
                Err(ArchiveError::Unlisted),
                "{kind:?}"
            );
        }
        assert!(tree(&codex_like(vec![dir("pkg/vendor/empty/")]), LISTED, 1024).is_ok());
    }

    #[test]
    fn a_listed_file_missing_twice_or_not_a_file_refuses_the_tree() {
        let mut more = LISTED.to_vec();
        more.push(("lib/libvoice.so", false));
        assert_eq!(
            tree(&codex_like(vec![]), &more, 1024),
            Err(ArchiveError::FileMissing(3))
        );
        assert_eq!(
            ArchiveError::FileMissing(3).word(),
            "archive_program_missing"
        );
        assert_eq!(ArchiveError::FileMissing(3).file_index(), Some(3));
        assert_eq!(
            tree(
                &codex_like(vec![file("pkg/vendor/rg", b"evil")]),
                LISTED,
                1024
            ),
            Err(ArchiveError::Duplicate)
        );
        for kind in [
            tar::EntryType::Symlink,
            tar::EntryType::Link,
            tar::EntryType::Directory,
        ] {
            let a = tar_gz(&[
                file("pkg/vendor/bin/codex", b"codex"),
                E {
                    name: "pkg/vendor/rg",
                    kind,
                    link: if kind == tar::EntryType::Directory {
                        ""
                    } else {
                        "pkg/vendor/bin/codex"
                    },
                    data: b"",
                },
                file("pkg/vendor/codex-package.json", b"{}"),
            ]);
            assert_eq!(
                tree(&a, LISTED, 1024),
                Err(ArchiveError::NotAFile),
                "{kind:?}"
            );
        }
    }

    /// A device or a FIFO anywhere refuses the tree, in the root or not; so does any path or link out of the archive.
    #[test]
    fn a_special_entry_or_a_path_out_anywhere_refuses_the_tree() {
        for kind in [
            tar::EntryType::Char,
            tar::EntryType::Block,
            tar::EntryType::Fifo,
        ] {
            for name in ["pkg/vendor/dev", "elsewhere/dev"] {
                let special = E {
                    name,
                    kind,
                    link: "",
                    data: b"",
                };
                assert_eq!(
                    tree(&codex_like(vec![special]), LISTED, 1024),
                    Err(ArchiveError::NotAFile),
                    "{kind:?} {name}"
                );
            }
        }
        for bad in ["../x", "pkg/../../x", "/etc/x"] {
            assert_eq!(
                tree(&codex_like(vec![file(bad, b"x")]), LISTED, 1024),
                Err(ArchiveError::UnsafePath),
                "{bad}"
            );
        }
        let out = E {
            name: "other/l",
            kind: tar::EntryType::Symlink,
            link: "../../etc/passwd",
            data: b"",
        };
        assert_eq!(
            tree(&codex_like(vec![out]), LISTED, 1024),
            Err(ArchiveError::UnsafePath)
        );
        // A listed path or a root with `..` is refused before anything is read.
        let mut sink = Mem::default();
        assert_eq!(
            extract_tree(
                &codex_like(vec![])[..],
                "pkg/../vendor",
                LISTED,
                &mut sink,
                1024
            ),
            Err(ArchiveError::UnsafePath)
        );
        assert_eq!(
            extract_tree(
                &codex_like(vec![])[..],
                "pkg/vendor",
                &[("../rg", true)],
                &mut sink,
                1024
            ),
            Err(ArchiveError::UnsafePath)
        );
        assert!(sink.0.is_empty());
    }

    /// t-15561: a link whose target cannot be read as a path is refused like a path out of the folder, in both readers, not skipped.
    /// Only Windows fails to read one (a target that is not Unicode, here the bytes ff fe); elsewhere any bytes are a path.
    #[cfg(windows)]
    #[test]
    fn a_link_target_that_is_not_unicode_refuses_the_archive() {
        fn unreadable_link(name: &str, kind: tar::EntryType) -> Vec<u8> {
            let mut h = tar::Header::new_old();
            {
                let old = h.as_old_mut();
                old.name[..name.len()].copy_from_slice(name.as_bytes());
                old.linkname[..2].copy_from_slice(&[0xff, 0xfe]);
            }
            h.set_entry_type(kind);
            h.set_mode(0o755);
            h.set_size(0);
            h.set_cksum();
            h.as_bytes().to_vec()
        }
        /// `head` (whole 512-byte headers) put before the entries of `rest`, a `.tar.gz` as `tar_gz` makes it.
        fn before(head: &[u8], rest: &[u8]) -> Vec<u8> {
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(rest)
                .read_to_end(&mut raw)
                .unwrap();
            let mut joined = head.to_vec();
            joined.extend_from_slice(&raw);
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(&joined).unwrap();
            gz.finish().unwrap()
        }
        for kind in [tar::EntryType::Symlink, tar::EntryType::Link] {
            let program = before(
                &unreadable_link("dir/l", kind),
                &tar_gz(&[file("agent", b"ok")]),
            );
            assert_eq!(
                take(&program, "agent", 1024),
                Err(ArchiveError::UnsafePath),
                "{kind:?}"
            );
            let tree_archive = before(&unreadable_link("pkg/vendor/l", kind), &codex_like(vec![]));
            assert_eq!(
                tree(&tree_archive, LISTED, 1024),
                Err(ArchiveError::UnsafePath),
                "{kind:?}"
            );
        }
    }

    /// agent-224: an entry whose name is empty or only `./` is refused as an unsafe path before anything reads its parts, in both
    /// readers.
    #[test]
    fn an_entry_with_no_name_is_an_unsafe_path() {
        for name in ["./", ".", "./."] {
            let a = tar_gz(&[file(name, b"x"), file("pkg/vendor/rg", b"rg")]);
            assert_eq!(
                take(&a, "agent", 1024),
                Err(ArchiveError::UnsafePath),
                "{name}"
            );
            assert_eq!(
                tree(&a, LISTED, 1024),
                Err(ArchiveError::UnsafePath),
                "{name}"
            );
        }
    }

    /// agent-224: a listed file whose mode asks for setuid or setgid refuses the tree; the entrypoint is a plain listed file, never a
    /// link (even to a listed one); an entry differing from a listed one only by case is not that file but an unlisted one.
    #[test]
    fn setuid_a_linked_entrypoint_and_a_case_twin_refuse_the_tree() {
        for mode in [0o4755, 0o2755, 0o6755] {
            let mut raw = Vec::new();
            for (name, data, m) in [
                ("pkg/vendor/bin/codex", &b"codex"[..], mode),
                ("pkg/vendor/rg", b"rg", 0o755),
                ("pkg/vendor/codex-package.json", b"{}", 0o644),
            ] {
                let mut h = tar::Header::new_gnu();
                h.set_path(name).unwrap();
                h.set_entry_type(tar::EntryType::Regular);
                h.set_mode(m);
                h.set_size(data.len() as u64);
                h.set_cksum();
                raw.extend_from_slice(h.as_bytes());
                raw.extend_from_slice(data);
                raw.resize(raw.len().div_ceil(512) * 512, 0);
            }
            raw.extend_from_slice(&[0u8; 1024]);
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(&raw).unwrap();
            let a = gz.finish().unwrap();
            assert_eq!(
                tree(&a, LISTED, 1024),
                Err(ArchiveError::UnsafeMode),
                "{mode:o}"
            );
        }
        assert_eq!(ArchiveError::UnsafeMode.word(), "archive_unsafe_mode");
        let linked = tar_gz(&[
            file("pkg/vendor/rg", b"rg"),
            E {
                name: "pkg/vendor/bin/codex",
                kind: tar::EntryType::Symlink,
                link: "../rg",
                data: b"",
            },
            file("pkg/vendor/codex-package.json", b"{}"),
        ]);
        assert_eq!(tree(&linked, LISTED, 1024), Err(ArchiveError::NotAFile));
        assert_eq!(
            tree(
                &codex_like(vec![file("pkg/vendor/RG", b"evil")]),
                LISTED,
                1024
            ),
            Err(ArchiveError::Unlisted)
        );
        assert_eq!(
            tree(
                &codex_like(vec![file("pkg/vendor/Bin/codex", b"evil")]),
                LISTED,
                1024
            ),
            Err(ArchiveError::Unlisted)
        );
    }

    #[test]
    fn a_trees_files_are_bounded_one_by_one() {
        assert_eq!(
            tree(&codex_like(vec![]), LISTED, 4),
            Err(ArchiveError::TooLarge),
            "codex-package.json is 2 bytes, codex 5"
        );
        assert!(tree(&codex_like(vec![]), LISTED, 5).is_ok());
    }

    #[test]
    fn a_url_names_a_tar_gz_by_its_ending() {
        assert!(is_tar_gz(
            "https://example.invalid/a/agent-1.0-linux.tar.gz"
        ));
        assert!(is_tar_gz("https://example.invalid/agent.TGZ?x=1#f"));
        assert!(!is_tar_gz("https://example.invalid/agent.zip"));
        assert!(!is_tar_gz("https://example.invalid/agent.tar.gz.sig"));
        assert!(!is_tar_gz("https://example.invalid/agent"));
    }
}
