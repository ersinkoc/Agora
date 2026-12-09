//! A private repository for the network half of a checkpoint fetch (t-4618).

use super::{fetch_remote_name, git_in, git_pinned, GitError, RUNS_PROGRAMS};
use crate::git::ref_paths::Unlinked;
use crate::git::{bounded, bounded_io, bounded_output, GitCommand, Pin, MAX_REF_ENTRIES};
use agora_platform::{ConfinedDir, EntryKind};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;

const CONFIG_LIMIT: u64 = 1024 * 1024;
const REF_LIMIT: u64 = 16 * 1024 * 1024;
const SHALLOW_LIMIT: u64 = 1024 * 1024;
const PRIVATE_REF_LIMIT: u64 = 64 * 1024;
const SCRATCH_PREFIX: &str = "checkpoint-agora-cpf-";

pub(super) struct Snapshot {
    dir: PathBuf,
    pin: Pin,
    common_dir: ConfinedDir,
    shallow: Option<Vec<u8>>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// At node startup, after taking the data-directory lock, discard only directories named by the checkpoint snapshot creator.
pub(crate) fn sweep_fetch_snapshots(data: &Path) {
    let Ok(entries) = fs::read_dir(data) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_snapshot = name
            .to_str()
            .and_then(|name| name.strip_prefix(SCRATCH_PREFIX))
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        if is_snapshot && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

impl Snapshot {
    pub(super) fn prepare(
        checkout: &Path,
        data: Option<&Path>,
        deadline: Instant,
    ) -> Result<Self, GitError> {
        let command = git_in(checkout);
        command.verify()?;
        let (admin, common) = match &command.pinned {
            Pin::Plain(git, ..) => (git, git),
            Pin::Dirs(admin, common, ..) => (admin, common),
            _ => return Err(refused("repository")),
        };
        let common_dir = held_dir(common)?;
        let shallow = read_optional(&common_dir, "shallow", SHALLOW_LIMIT)?;
        #[cfg(test)]
        let test_data = std::env::temp_dir();
        #[cfg(test)]
        let data = data.or(Some(test_data.as_path()));
        let data = data.ok_or_else(|| refused("node data directory"))?;
        let name = fetch_remote_name().ok_or_else(|| refused("random"))?;
        let dir = data.join(format!("checkpoint-{name}"));
        fs::create_dir(&dir).map_err(io_error)?;
        let snapshot = Self {
            dir,
            pin: command.pinned.clone(),
            common_dir,
            shallow,
        };
        agora_platform::ensure_private_dir(&snapshot.dir).map_err(io_error)?;
        snapshot.seed_config(checkout, admin, deadline)?;
        snapshot.seed_repository(checkout, common, deadline)?;
        command.verify()?;
        Ok(snapshot)
    }

    fn seed_config(
        &self,
        checkout: &Path,
        admin: &Path,
        deadline: Instant,
    ) -> Result<(), GitError> {
        let input = self.dir.join("checkout-config");
        let local = read_optional(&self.common_dir, "config", CONFIG_LIMIT)?.unwrap_or_default();
        let settings = checked_config(self.checkout_command(checkout), &input, &local, deadline)?;
        if settings.worktree_config {
            if let Some(worktree) =
                read_optional(&held_dir(admin)?, "config.worktree", CONFIG_LIMIT)?
            {
                checked_config(self.checkout_command(checkout), &input, &worktree, deadline)?;
            }
        }
        fs::remove_file(input).map_err(io_error)?;
        // The private repository uses files for refs and needs just the checked object format.
        fs::write(self.dir.join("config"), settings.bare_config()).map_err(io_error)
    }

    fn seed_repository(
        &self,
        checkout: &Path,
        common: &Path,
        deadline: Instant,
    ) -> Result<(), GitError> {
        fs::create_dir_all(self.dir.join("objects/info")).map_err(io_error)?;
        fs::create_dir(self.dir.join("refs")).map_err(io_error)?;
        fs::create_dir(self.dir.join("hooks")).map_err(io_error)?;
        fs::write(self.dir.join("HEAD"), b"ref: refs/heads/agora-none\n").map_err(io_error)?;
        let objects = common.join("objects");
        let objects = objects
            .to_str()
            .filter(|s| !s.contains(['\n', '\r']) && !s.starts_with('"'))
            .ok_or_else(|| refused("object directory path"))?;
        // Git follows the checkout's existing alternates from this object directory. The caller's repository pin checks their
        // recorded baseline before and after the network command.
        fs::write(
            self.dir.join("objects/info/alternates"),
            format!("{objects}\n"),
        )
        .map_err(io_error)?;
        if let Some(shallow) = &self.shallow {
            fs::write(self.dir.join("shallow"), shallow).map_err(io_error)?;
        }
        let refs = self.dir.join("packed-refs");
        // These are optional negotiation tips. Git can fetch with a subset in a repository with many refs.
        let count = format!("--count={MAX_REF_ENTRIES}");
        let mut command = self.checkout_command(checkout);
        command
            .command
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "");
        let (status, _) = bounded_output(
            command,
            &[
                "for-each-ref",
                &count,
                "--sort=refname",
                "--format=%(objectname) %(refname)",
            ],
            deadline,
            File::create(&refs).map_err(io_error)?.into(),
            0,
        )?;
        if !status.success() {
            return Err(refused("repository refs"));
        }
        if fs::metadata(&refs).map_err(io_error)?.len() > REF_LIMIT {
            fs::remove_file(refs).map_err(io_error)?;
        }
        Ok(())
    }

    pub(super) fn command(&self, checkout: &Path) -> GitCommand {
        let mut command = self.checkout_command(checkout);
        command
            .command
            .env("GIT_DIR", &self.dir)
            .env("GIT_COMMON_DIR", &self.dir)
            .env_remove("GIT_WORK_TREE")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_NO_LAZY_FETCH", "1");
        command
    }

    fn checkout_command(&self, checkout: &Path) -> GitCommand {
        git_pinned(checkout, self.pin.clone())
    }

    pub(super) fn publish(
        &self,
        checkout: &Path,
        refspecs: &[String],
        deadline: Instant,
    ) -> Result<(), GitError> {
        let command = self.checkout_command(checkout);
        command.verify()?;
        self.verify_shallow()?;
        let scratch = ConfinedDir::open_root(&self.dir).map_err(io_error)?;
        if read_optional(&scratch, "shallow", SHALLOW_LIMIT)? != self.shallow {
            return Err(refused("fetch changed the shallow boundary"));
        }
        let names = refspecs
            .iter()
            .map(|spec| {
                spec.split_once(':')
                    .map(|(_, name)| name)
                    .ok_or_else(|| refused("refspec"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.check_reflogs(&names)?;
        let transaction = self.ref_transaction(checkout, &names, deadline)?;
        self.publish_packs(&command, deadline)?;
        command.verify()?;
        self.verify_shallow()?;
        self.check_reflogs(&names)?;
        let mut update = self.checkout_command(checkout);
        update
            .command
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_COMMITTER_NAME", "Agora checkpoint")
            .env("GIT_COMMITTER_EMAIL", "checkpoint@localhost");
        let (status, _) = bounded_io(
            update,
            &["-c", "core.logAllRefUpdates=false", "update-ref", "--stdin"],
            deadline,
            File::open(transaction).map_err(io_error)?.into(),
            Stdio::null(),
            0,
        )?;
        self.check_reflogs(&names)?;
        if !status.success() {
            return Err(refused("publish ref"));
        }
        Ok(())
    }

    fn ref_transaction(
        &self,
        checkout: &Path,
        names: &[&str],
        deadline: Instant,
    ) -> Result<PathBuf, GitError> {
        let refs = self.dir.join("fetched-refs");
        let mut args = vec!["for-each-ref", "--format=%(objectname) %(refname)"];
        args.extend_from_slice(names);
        let (status, _) = bounded_output(
            self.command(checkout),
            &args,
            deadline,
            File::create(&refs).map_err(io_error)?.into(),
            0,
        )?;
        if !status.success() {
            return Err(refused("fetched refs"));
        }
        let bytes = agora_platform::read_small_regular_file_no_follow(&refs, PRIVATE_REF_LIMIT)
            .map_err(io_error)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| refused("fetched refs"))?;
        let refs: std::collections::BTreeMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once(' ').map(|(oid, name)| (name, oid)))
            .collect();
        let path = self.dir.join("update-refs");
        let mut transaction = File::create(&path).map_err(io_error)?;
        for name in names {
            let oid = refs
                .get(name)
                .filter(|oid| {
                    matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .ok_or_else(|| refused("fetched ref"))?;
            writeln!(transaction, "option no-deref\nupdate {name} {oid}").map_err(io_error)?;
        }
        Ok(path)
    }

    fn check_reflogs(&self, names: &[&str]) -> Result<(), GitError> {
        check_reflogs(&self.common_dir, names)
    }

    fn verify_shallow(&self) -> Result<(), GitError> {
        if read_optional(&self.common_dir, "shallow", SHALLOW_LIMIT)? != self.shallow {
            return Err(refused("shallow boundary changed"));
        }
        Ok(())
    }

    fn publish_packs(&self, command: &GitCommand, deadline: Instant) -> Result<(), GitError> {
        let source = self.dir.join("objects/pack");
        let entries = match fs::read_dir(source) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(io_error(error)),
        };
        let target = self
            .common_dir
            .subdir(OsStr::new("objects"), false)
            .map_err(io_error)?
            .subdir(OsStr::new("pack"), true)
            .map_err(io_error)?;
        for entry in entries {
            let entry = entry.map_err(io_error)?;
            let name = entry.file_name();
            if entry.path().extension() != Some(OsStr::new("pack")) {
                continue;
            }
            let index = entry.path().with_extension("idx");
            command.verify()?;
            self.verify_shallow()?;
            copy_pack_file(&target, &entry.path(), &name, deadline)?;
            let index_name = index
                .file_name()
                .ok_or_else(|| refused("pack index name"))?;
            // Git discovers the pack through its index. Publish the data before making the index visible.
            copy_pack_file(&target, &index, index_name, deadline)?;
            command.verify()?;
        }
        target.sync().map_err(io_error)
    }
}

fn copy_pack_file(
    target: &ConfinedDir,
    source: &Path,
    name: &OsStr,
    deadline: Instant,
) -> Result<(), GitError> {
    let mut source = agora_platform::open_read_no_follow(source).map_err(io_error)?;
    let temp_name = format!(
        "tmp_{}",
        fetch_remote_name().ok_or_else(|| refused("random"))?
    );
    let temp = OsStr::new(&temp_name);
    let mut output = target.create_new(temp, 0o444).map_err(io_error)?;
    let result = (|| {
        let mut buf = [0; 64 * 1024];
        loop {
            if Instant::now() >= deadline {
                return Err(refused("pack publication timed out"));
            }
            let n = source.read(&mut buf).map_err(io_error)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n]).map_err(io_error)?;
        }
        output.sync_all().map_err(io_error)?;
        match target.entry(name).map_err(io_error)? {
            Some(entry) if entry.kind == EntryKind::File => {
                // A concurrent Git operation has already installed this content-addressed file.
                target.remove_owned(&output, temp).map_err(io_error)
            }
            Some(_) => Err(refused("pack name is not a regular file")),
            None => target.rename_over(&output, temp, name).map_err(io_error),
        }
    })();
    if result.is_err() {
        let _ = target.remove_owned(&output, temp);
    }
    result
}

/// The reflogs of `names` in the held shared Git folder `common`: never reached through a link on their way, and a plain file with
/// one name or nothing (t-4618 r4, through the node's one walk for this, [`crate::git::ref_paths`]).
fn check_reflogs(common: &ConfinedDir, names: &[&str]) -> Result<(), GitError> {
    if names.iter().any(|name| !name.contains('/')) {
        return Err(refused("reflog name"));
    }
    let paths: Vec<String> = names.iter().map(|name| format!("logs/{name}")).collect();
    crate::git::ref_paths::refuse_linked_in(common, &paths).map_err(|error| match error {
        Unlinked::Linked => refused("reflog is not a regular file"),
        Unlinked::Io(error) => io_error(error),
    })
}

fn held_dir(path: &Path) -> Result<ConfinedDir, GitError> {
    let held = ConfinedDir::open_root(path).map_err(io_error)?;
    // The kernel's spelling (`\\?\` on Windows) against the pin's plain one, as `ref_paths::refuse_linked` compares.
    if agora_platform::plain_spelling(held.real_path().map_err(io_error)?) != path {
        return Err(refused("repository directory moved"));
    }
    Ok(held)
}

fn read_optional(dir: &ConfinedDir, name: &str, limit: u64) -> Result<Option<Vec<u8>>, GitError> {
    let file = match dir.open_read(OsStr::new(name)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(error)),
    };
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > limit {
        return Err(refused("repository metadata too large"));
    }
    Ok(Some(bytes))
}

#[derive(Default)]
struct Settings {
    version: u8,
    object_format: Option<&'static str>,
    compat_format: Option<&'static str>,
    worktree_config: bool,
}

impl Settings {
    fn bare_config(&self) -> String {
        let mut config = format!(
            "[core]\n\tbare = true\n\trepositoryFormatVersion = {}\n",
            self.version
        );
        if let Some(format) = self.object_format {
            config += &format!("[extensions]\n\tobjectFormat = {format}\n");
            if let Some(compat) = self.compat_format {
                config += &format!("\tcompatObjectFormat = {compat}\n");
            }
        }
        config
    }
}

fn checked_config(
    command: GitCommand,
    input: &Path,
    bytes: &[u8],
    deadline: Instant,
) -> Result<Settings, GitError> {
    let path = input.to_str().ok_or_else(|| refused("config copy path"))?;
    fs::write(input, bytes).map_err(io_error)?;
    let keys = format!(
        r"({RUNS_PROGRAMS})|^(include\.|includeif\.|remote\..*\.promisor$|core\.repositoryformatversion$|extensions\.(partialclone|objectformat|compatobjectformat|worktreeconfig)$)"
    );
    let (status, out) = bounded(
        command,
        &[
            "config",
            "--file",
            path,
            "--no-includes",
            "--null",
            "--get-regexp",
            &keys,
        ],
        deadline,
        CONFIG_LIMIT + 1,
    )?;
    if status.code() == Some(1) && out.is_empty() {
        return Ok(Settings::default());
    }
    if !status.success() || out.len() as u64 > CONFIG_LIMIT {
        return Err(refused("config copy not read"));
    }
    let mut settings = Settings::default();
    let text = std::str::from_utf8(&out).map_err(|_| refused("config copy encoding"))?;
    for entry in text.split_terminator('\0') {
        let (key, value) = entry
            .split_once('\n')
            .map_or((entry, None), |(key, value)| (key, Some(value)));
        let text = value.unwrap_or_default();
        match key {
            "extensions.partialclone" => return Err(refused("partial clone; use a full clone")),
            key if key.starts_with("remote.") && key.ends_with(".promisor") => {
                if enabled(value) {
                    return Err(refused("promisor remote; use a full clone"));
                }
            }
            "core.repositoryformatversion" => {
                settings.version = text
                    .parse()
                    .ok()
                    .filter(|v| *v <= 1)
                    .ok_or_else(|| refused("repository format version"))?;
            }
            "extensions.objectformat" => settings.object_format = Some(object_format(text)?),
            "extensions.compatobjectformat" => settings.compat_format = Some(object_format(text)?),
            "extensions.worktreeconfig" => settings.worktree_config = enabled(value),
            _ => return Err(refused("checkout config")),
        }
    }
    Ok(settings)
}

fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|value| {
        !matches!(
            value.to_ascii_lowercase().as_str(),
            "" | "false" | "no" | "off" | "0"
        )
    })
}

fn object_format(value: &str) -> Result<&'static str, GitError> {
    match value {
        "sha1" => Ok("sha1"),
        "sha256" => Ok("sha256"),
        _ => Err(refused("object format")),
    }
}

fn io_error(error: io::Error) -> GitError {
    GitError::Io(error.to_string())
}

fn refused(reason: &str) -> GitError {
    GitError::Io(format!("checkpoint fetch refused: {reason}"))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// t-4618 r4: a reflog with a second name (hard-linked to a file elsewhere) is refused, and that file is unchanged; a plain one with
    /// one name, or none, passes.
    #[test]
    fn reflog_validation_refuses_a_hard_linked_log() {
        let root = std::env::temp_dir().join(fetch_remote_name().unwrap());
        let logs = root.join("logs");
        let name = "refs/agora/checkpoint/74/branch";
        fs::create_dir_all(logs.join("refs/agora/checkpoint/74")).unwrap();
        let held = ConfinedDir::open_root(&root).unwrap();
        assert!(check_reflogs(&held, &[name]).is_ok(), "no log yet");
        fs::write(logs.join(name), b"own\n").unwrap();
        assert!(check_reflogs(&held, &[name]).is_ok(), "a log with one name");
        let canary = root.join("canary");
        fs::write(&canary, b"unchanged").unwrap();
        fs::remove_file(logs.join(name)).unwrap();
        fs::hard_link(&canary, logs.join(name)).unwrap();
        assert!(check_reflogs(&held, &[name]).is_err());
        assert_eq!(fs::read(&canary).unwrap(), b"unchanged");
        drop(held);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reflog_validation_refuses_a_link_without_touching_its_target() {
        let root = std::env::temp_dir().join(fetch_remote_name().unwrap());
        let logs = root.join("logs");
        let name = "refs/agora/checkpoint/74/branch";
        fs::create_dir_all(logs.join("refs/agora/checkpoint/74")).unwrap();
        let canary = root.join("canary");
        fs::write(&canary, b"unchanged").unwrap();
        std::os::unix::fs::symlink(&canary, logs.join(name)).unwrap();
        let held = ConfinedDir::open_root(&root).unwrap();
        assert!(check_reflogs(&held, &[name]).is_err());
        assert_eq!(fs::read(&canary).unwrap(), b"unchanged");
        drop(held);
        fs::remove_dir_all(root).unwrap();
    }
}
