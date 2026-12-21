//! The global git configuration a confined agent gets (ADR-0078).
//!
//! A confined agent cannot read the person's `~/.gitconfig` (it can hold credentials and settings that make git run a program), and
//! git stops on an unreadable one. So the node writes a small file of its own, with the values of a fixed list of harmless keys, and
//! points git at it (`GIT_CONFIG_GLOBAL`, `GIT_CONFIG_NOSYSTEM=1`). Nothing else of the person's configuration is copied; the node
//! adds only keys of its own (G015's companion files, and on Windows the TLS library, t-2847).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The only keys copied (ADR-0078, decision 2). A key is added only by a later ADR.
pub const ALLOWED: &[&str] = &[
    "user.name",
    "user.email",
    "init.defaultBranch",
    "core.autocrlf",
    "core.ignorecase",
    "core.filemode",
    "pull.rebase",
    "push.default",
    "push.autoSetupRemote",
    "color.ui",
];

/// Free text keys: a person's name and address may hold spaces and any printable character. Every other key is a word or a
/// boolean, so its value must be one.
const FREE_TEXT: &[&str] = &["user.name", "user.email"];

const MAX_VALUE: usize = 512;

/// Whether `key` is on the allow-list. Git compares section and variable names without case, so the comparison does too: `User.Name`
/// is the same key.
pub fn is_allowed(key: &str) -> bool {
    ALLOWED.iter().any(|a| a.eq_ignore_ascii_case(key))
}

/// A value that can be written into a quoted git config value as it is, once `\` and `"` are escaped; `None` for one that cannot (a
/// control character, which would end the line or be read as an escape, an empty or oversized value, or, for a key that is not free
/// text, anything but letters, digits, `_`, `-` and `.`).
fn clean(key: &str, value: &str) -> Option<String> {
    if value.is_empty() || value.len() > MAX_VALUE || value.chars().any(char::is_control) {
        return None;
    }
    if !FREE_TEXT.iter().any(|f| f.eq_ignore_ascii_case(key))
        && !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return None;
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    Some(out)
}

/// The text of the file for these `(key, value)` pairs, as read from the person's configuration: only allow-listed keys with a value
/// that can be written safely, grouped by section, in the order of [`ALLOWED`]. Empty when nothing qualifies.
pub fn render(values: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut section = "";
    for allowed in ALLOWED {
        let Some((_, value)) = values.iter().find(|(k, _)| k.eq_ignore_ascii_case(allowed)) else {
            continue;
        };
        let Some(quoted) = clean(allowed, value) else {
            continue;
        };
        let Some((sec, name)) = allowed.split_once('.') else {
            continue;
        };
        if sec != section {
            out.push_str(&format!("[{sec}]\n"));
            section = sec;
        }
        out.push_str(&format!("\t{name} = {quoted}\n"));
    }
    out
}

/// One key of the person's own global configuration, asked of git itself, hardened: `--global` only (no repository, no system file),
/// `--no-includes` (an `include` or `includeIf` is not followed), `-z` (the value comes back exactly, to its last byte), no prompt, no
/// pager. `None` when the key is not set or git cannot answer.
pub fn read_key(key: &str) -> Option<String> {
    let out = key_command(key)?.output().ok()?;
    key_value(out.status, out.stdout)
}

/// The hardened `git config` command [`read_key`] runs for `key` (`None` for a key not on the allow-list), for a caller that runs it
/// under its own limits (`agora doctor`, audit F68).
pub(crate) fn key_command(key: &str) -> Option<Command> {
    if !is_allowed(key) {
        return None;
    }
    Some(hardened_get(key, &[]))
}

/// The hardened `git config --global --get` of [`key_command`], for any key (callers decide which).
fn hardened_get(key: &str, extra: &[&str]) -> Command {
    let mut c = Command::new("git");
    agora_platform::no_console_window(&mut c);
    c.args(["config", "--global", "--no-includes", "-z"])
        .args(extra)
        .args(["--get", key])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        // Nothing the node was started with may stand in for the person's own file.
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("GIT_CONFIG_SYSTEM")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE");
    if let Some(dir) = std::env::temp_dir().to_str() {
        // Not inside any repository, whatever the node's own folder is.
        c.current_dir(dir);
    }
    c
}

/// G015: the person's own files git reads besides its configuration, and stops on when it cannot read them: the excludes file (the
/// person's `core.excludesFile`, else `$XDG_CONFIG_HOME/git/ignore` or `~/.config/git/ignore`) and the attributes file (likewise,
/// `attributes`). A confined agent never reads the person's home folder, so the node copies them beside the generated configuration
/// ([`companions`]) and points git at the copies: the person's ignore rules keep working and the home folder stays closed. Only these two
/// keys are read, and only as paths; the copies hold the files' text (ignore patterns, attribute lines), which runs nothing by itself
/// (a filter or diff driver an attribute names must be defined in configuration, which is never copied).
const COMPANIONS: [(&str, &str); 2] = [
    ("core.excludesFile", "ignore"),
    ("core.attributesFile", "attributes"),
];

/// The most of a person's excludes or attributes file that is copied; a longer one is copied as empty.
pub const MAX_COMPANION_BYTES: u64 = 1024 * 1024;

/// The copies beside the generated file `config` (G015): `<config>.ignore` and `<config>.attributes`, which the agent may read.
pub fn companions(config: &Path) -> [PathBuf; 2] {
    COMPANIONS.map(|(_, name)| {
        let mut p = config.as_os_str().to_owned();
        p.push(".");
        p.push(name);
        PathBuf::from(p)
    })
}

/// Where the person's file of `key` is (G015): their own setting, a path as git reads it (`~/` expanded), else git's default.
fn person_file(key: &str, name: &str) -> Option<PathBuf> {
    let set = hardened_get(key, &["--type=path"])
        .output()
        .ok()
        .and_then(|o| key_value(o.status, o.stdout))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    set.or_else(|| {
        let xdg = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let base = xdg.or_else(|| crate::usage_files::home_dir().map(|h| h.join(".config")))?;
        Some(base.join("git").join(name))
    })
}

/// The text of the person's file at `path`, at most [`MAX_COMPANION_BYTES`]; empty when there is none, it cannot be read, it is longer,
/// or it is not a regular file. Opened without waiting (G015 review F1: a FIFO there, or a link to one, would otherwise hold the agent's
/// start until a writer came) and checked on the handle.
fn companion_text(path: Option<&Path>) -> Vec<u8> {
    use std::io::Read;
    let Some(file) = path.and_then(|p| agora_platform::open_read(p).ok()) else {
        return Vec::new();
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Vec::new();
    }
    let mut text = Vec::new();
    match file.take(MAX_COMPANION_BYTES + 1).read_to_end(&mut text) {
        Ok(n) if (n as u64) <= MAX_COMPANION_BYTES => text,
        _ => Vec::new(),
    }
}

/// G015: lets the agent read the copies beside its generated file (`profile.git_config`), as files the node wrote for it below its own
/// folder (`node_reads`: macOS reopens them after its deny, read only).
pub fn grant_companions(profile: &mut agora_platform::Sandbox) {
    let Some(config) = profile.git_config.clone() else {
        return;
    };
    for copy in companions(&config) {
        if copy.is_file() {
            profile.read.push(copy.clone());
            profile.node_reads.push(copy);
        }
    }
}

/// `path` as a quoted git config value, `None` for one that cannot be written as one (a control character, not UTF-8). Spelled without
/// Windows' verbatim `\\?\` prefix where the plain spelling names the same file (t-799): Git for Windows 2.56 refuses such a
/// `core.excludesFile` ("cannot use ... as an exclude file") and stops, so every confined agent's git failed.
fn quoted_path(path: &Path) -> Option<String> {
    let path = agora_platform::plain_spelling(path.to_path_buf());
    let text = path.to_str()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    Some(out)
}

/// The value in what [`key_command`] printed, `None` when it did not end successfully (the key is not set, or git cannot answer).
pub(crate) fn key_value(status: std::process::ExitStatus, stdout: Vec<u8>) -> Option<String> {
    if status.code() != Some(0) {
        return None;
    }
    let text = String::from_utf8(stdout).ok()?;
    Some(text.strip_suffix('\0').unwrap_or(&text).to_string())
}

/// Every allow-listed key that the person has set, with its value.
pub fn read_allowed() -> Vec<(String, String)> {
    ALLOWED
        .iter()
        .filter_map(|k| read_key(k).map(|v| ((*k).to_string(), v)))
        .collect()
}

/// Whether the agents have no git identity: no `user.name` or no `user.email` that [`read_key`] finds, which is exactly what is copied
/// (so an identity only in an `include` or the system file is reported missing, because a confined agent would not get it either).
/// `agora doctor` names it on a machine that confines agents (decision 5), asking through [`key_command`] with a time limit.
pub fn identity_missing() -> bool {
    identity_missing_with(read_key)
}

/// [`identity_missing`] with each key read by `read` (the doctor's reads are time-limited, audit F68).
pub(crate) fn identity_missing_with(mut read: impl FnMut(&str) -> Option<String>) -> bool {
    IDENTITY
        .iter()
        .any(|k| read(k).is_none_or(|v| v.trim().is_empty()))
}

/// The keys that make up the git identity a confined agent commits with.
const IDENTITY: [&str; 2] = ["user.name", "user.email"];

/// A short, stable (across runs and versions, unlike `DefaultHasher`) number for a path: FNV-1a over its bytes, folded to 32 bits.
pub(crate) fn place_hash(path: &Path) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    (h ^ (h >> 32)) as u32 // truncation intended: the low 32 bits of the folded hash
}

/// A staging file beside the final file, so the rename stays on the same filesystem.
fn temp_name(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    PathBuf::from(name)
}

/// The node-owned directory for generated Git configuration (ADR-0098).
pub fn directory(data_dir: &Path) -> PathBuf {
    data_dir.join("git-config")
}

/// Writes a fresh file for this launch. A concurrent launch in the same worktree keeps its own
/// file and the read grant for its inode or ACL.
pub fn write_for(data_dir: &Path) -> Option<PathBuf> {
    write_for_result(data_dir).ok()
}

/// [`write_for`] with the reason it failed.
pub fn write_for_result(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = directory(data_dir);
    agora_platform::ensure_private_dir(&dir)?;
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| std::io::Error::other(e.to_string()))?;
    let path = dir.join(format!("agent-{:032x}", u128::from_ne_bytes(nonce)));
    // G015: the copies first, so the file that names them is never there without them.
    let copies = companions(&path);
    let written = (|| {
        for (target, (key, name)) in copies.iter().zip(COMPANIONS) {
            use std::io::Write;
            let text = companion_text(person_file(key, name).as_deref());
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .and_then(|mut f| f.write_all(&text))?;
        }
        write_to(&path, &read_allowed(), Some(&copies))
    })();
    if written.is_err() {
        // No launch file names them: they go now, not with a launch that never was.
        for copy in &copies {
            let _ = std::fs::remove_file(copy);
        }
    }
    written
}

/// Whether `name` is one [`write_for`] gives a launch's file: `agent-` and 32 lowercase hex digits.
pub(crate) fn launch_file_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_prefix("agent-"))
        .is_some_and(|hex| {
            hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// One launch's generated file (#933): it is removed when this is dropped. The node keeps it beside what the launch started (the
/// terminal's handle, the adapter's entry), and drops it once that process is ended and collected, is replaced by a restart (which
/// writes a fresh file of its own), or never started (a start that fails after the file was written).
#[derive(Debug)]
pub struct LaunchFile {
    path: PathBuf,
    /// t-6584 step 5: a file taken over from an earlier node ([`LaunchFile::take_over`]) is removed through what was checked then: the
    /// folder held open and each file held open, so only those very files go, never anything put under their names since.
    taken: Option<Box<Taken>>,
}

#[derive(Debug)]
struct Taken {
    dir: agora_platform::ConfinedDir,
    /// The file and each of its companions found then, by name, held open.
    files: Vec<(std::ffi::OsString, std::fs::File)>,
}

impl LaunchFile {
    /// Takes ownership of the file at `path`, which [`write_for`] made for one launch.
    pub fn new(path: PathBuf) -> Self {
        Self { path, taken: None }
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// t-6584 step 5 (ADR-0160 Amendment A): takes over the file an earlier node wrote for the launch of an agent this node takes up
    /// from the holder, so it is removed when that agent ends here. The caller takes it only for the very process that launch
    /// started (`take_up_confinement`). Only a name [`write_for`] makes (`agent-` and 32 hex digits) directly in this node's own
    /// folder ([`directory`] of `data_dir`'s real path, as a launch names it) is taken, and only while it is a regular file there.
    /// The folder is opened without following a link (refused when it is one), and the file and its companions are opened in it
    /// without following one; all are held open. The removal ([`Drop`]) removes a name only while it is still the file held open
    /// (device and inode, `ConfinedDir::remove_owned`) in the folder held open: a link or another file put there since stays, and
    /// nothing is looked up by path again. The check and the removal are two calls: a name renamed between them can go, which only
    /// a writer in this node's private folder can do, and such a writer could remove it anyway (`docs/specs/holder-link.md`). Anything else is `None` and nothing is removed. Unix only (`None` elsewhere: no node
    /// records such a file there).
    pub fn take_over(data_dir: &Path, path: &Path) -> Option<Self> {
        if !cfg!(unix) {
            return None;
        }
        let name = path.file_name()?;
        let plain = launch_file_name(name);
        // The folder as a launch names it: the data folder's real path (`Sandboxes::git_config`).
        let data_dir = std::fs::canonicalize(data_dir).ok()?;
        if !plain || directory(&data_dir).join(name) != path {
            return None;
        }
        let dir = agora_platform::ConfinedDir::open_root(&data_dir)
            .and_then(|root| root.subdir(std::ffi::OsStr::new("git-config"), false))
            .ok()?;
        let mut files = vec![(name.to_os_string(), dir.open_read(name).ok()?)];
        // G015's copies: each one there now, held the same way; one missing or not a regular file is left alone.
        for copy in companions(path) {
            if let Some(n) = copy.file_name() {
                if let Ok(f) = dir.open_read(n) {
                    files.push((n.to_os_string(), f));
                }
            }
        }
        Some(Self {
            path: path.to_path_buf(),
            taken: Some(Box::new(Taken { dir, files })),
        })
    }
}

impl Drop for LaunchFile {
    fn drop(&mut self) {
        // t-6584 step 5: a file taken over goes only as the very file found then.
        if let Some(taken) = &self.taken {
            let Taken { dir, files } = taken.as_ref();
            for (name, file) in files {
                let _ = dir.remove_owned(file, name);
            }
            return;
        }
        // Through the folder held open, so a link where the folder was is not followed. Already gone (removed by hand, or the
        // folder with it) is fine: there is nothing left to remove.
        let (Some(folder), Some(name)) = (self.path.parent(), self.path.file_name()) else {
            return;
        };
        let (Some(root), Some(sub)) = (folder.parent(), folder.file_name()) else {
            return;
        };
        if let Ok(dir) =
            agora_platform::ConfinedDir::open_root(root).and_then(|r| r.subdir(sub, false))
        {
            let _ = dir.remove_file(name);
            // G015: its copies of the person's excludes and attributes files.
            for copy in companions(&self.path) {
                if let Some(n) = copy.file_name() {
                    let _ = dir.remove_file(n);
                }
            }
        }
    }
}

/// t-2847: the section that names git's TLS library (`backend`, [`agora_platform::CONFINED_GIT_SSL_BACKEND`]), a key the node writes
/// itself, never one copied from the person's `http.*`; empty for `None`.
fn tls_section(backend: Option<&str>) -> String {
    backend
        .map(|b| format!("[http]\n\tsslBackend = {b}\n"))
        .unwrap_or_default()
}

/// Writes the file at `path` (its folder made ready by the caller); with `copies` (G015), it points git's excludes and attributes files at
/// them. It also names git's TLS library where the platform needs one ([`tls_section`]).
fn write_to(
    path: &Path,
    values: &[(String, String)],
    copies: Option<&[PathBuf; 2]>,
) -> std::io::Result<PathBuf> {
    let path = path.to_path_buf();
    let tmp = temp_name(&path);
    let _ = std::fs::remove_file(&tmp);
    let mut text = render(values);
    if let Some([excludes, attributes]) = copies {
        let (Some(e), Some(a)) = (quoted_path(excludes), quoted_path(attributes)) else {
            return Err(std::io::Error::other("copies cannot be named"));
        };
        text.push_str(&format!(
            "[core]\n\texcludesFile = {e}\n\tattributesFile = {a}\n"
        ));
    }
    text.push_str(&tls_section(agora_platform::CONFINED_GIT_SSL_BACKEND));
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
    }
    // A scanner may briefly hold the staging file on Windows. Retry sharing and access errors.
    let mut last = None;
    for _ in 0..5 {
        match std::fs::rename(&tmp, &path) {
            Ok(()) => return Ok(path),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy
                ) =>
            {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
            .collect()
    }

    /// t-799: the excludes file named as the node names it (from a canonical path, `\\?\` on Windows) is one git reads. Git for Windows
    /// refused the verbatim spelling and stopped, so every confined agent's `git status` failed.
    #[test]
    fn an_excludes_file_from_a_canonical_path_is_read_by_git() {
        let git_here = std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !git_here {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-gitcfg-excl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        // Every git here reads a scratch configuration only, never the person's own `~/.gitconfig` (agent-73, t-799).
        let git = |args: &[&str], config: &Path| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", config)
                .output()
                .unwrap()
        };
        let empty = dir.join("empty");
        std::fs::write(&empty, "").unwrap();
        assert!(git(&["init", "-q"], &empty).status.success());
        std::fs::write(repo.join("kept.txt"), "x").unwrap();
        std::fs::write(repo.join("hidden.txt"), "x").unwrap();
        std::fs::write(dir.join("x.ignore"), "hidden.txt\n").unwrap();
        let ignore = std::fs::canonicalize(dir.join("x.ignore")).unwrap();
        let config = dir.join("config");
        std::fs::write(
            &config,
            format!(
                "[core]\n\texcludesFile = {}\n",
                quoted_path(&ignore).unwrap()
            ),
        )
        .unwrap();
        let out = git(&["status", "--porcelain"], &config);
        let text = String::from_utf8_lossy(&out.stdout);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(text.contains("kept.txt"), "{text}");
        assert!(
            !text.contains("hidden.txt"),
            "the excludes file was read: {text}"
        );
    }

    #[test]
    fn only_the_listed_keys_pass() {
        for k in ALLOWED {
            assert!(is_allowed(k), "{k}");
        }
        assert!(is_allowed("User.Email"));
        for k in [
            "credential.helper",
            "credential.https://example.com.helper",
            "includeIf.gitdir:/x/.path",
            "include.path",
            "url.https://t@example.com/.insteadOf",
            "alias.x",
            "alias.!x",
            "core.sshCommand",
            "core.hooksPath",
            "core.fsmonitor",
            "core.pager",
            "core.editor",
            "http.extraHeader",
            "commit.gpgsign",
            "gpg.program",
            "user.signingkey",
            "user.name.extra",
            "",
        ] {
            assert!(!is_allowed(k), "{k}");
        }
    }

    #[test]
    fn dangerous_keys_never_reach_the_text() {
        let text = render(&pairs(&[
            ("user.name", "Ada Example"),
            ("user.email", "ada@example.com"),
            ("credential.helper", "store"),
            ("includeIf.gitdir:/x/.path", "/etc/evil"),
            (
                "url.https://t@example.com/.insteadOf",
                "https://example.com/",
            ),
            ("alias.x", "!rm -rf /"),
            ("core.sshCommand", "ssh -i /k"),
            ("commit.gpgsign", "true"),
            ("core.hooksPath", "/h"),
        ]));
        assert_eq!(
            text,
            "[user]\n\tname = \"Ada Example\"\n\temail = \"ada@example.com\"\n"
        );
    }

    #[test]
    fn an_unset_key_is_left_out_and_nothing_is_an_empty_file() {
        assert_eq!(render(&[]), "");
        let t = render(&pairs(&[("init.defaultBranch", "main")]));
        assert_eq!(t, "[init]\n\tdefaultBranch = \"main\"\n");
    }

    #[test]
    fn a_value_cannot_add_keys_or_sections() {
        let text = render(&pairs(&[
            ("user.name", "Eve\n[credential]\n\thelper = !x"),
            ("user.email", "a@b\r\n[core]\n\tsshCommand = x"),
            ("pull.rebase", "true\n[alias]\n\tx = !y"),
            ("core.autocrlf", "input\0"),
            ("push.default", "simple]"),
        ]));
        assert_eq!(text, "");
        // A quote and a backslash are escaped, so they cannot end the value early.
        let text = render(&pairs(&[(
            "user.name",
            r#"Eve" ; [core] sshCommand = x \"#,
        )]));
        assert_eq!(
            text,
            "[user]\n\tname = \"Eve\\\" ; [core] sshCommand = x \\\\\"\n"
        );
        // The comment characters stay inside the quotes.
        assert!(render(&pairs(&[("user.name", "A # B ; C")])).contains("\"A # B ; C\""));
    }

    #[test]
    fn oversized_values_are_dropped() {
        assert_eq!(
            render(&pairs(&[("user.name", &"x".repeat(MAX_VALUE + 1))])),
            ""
        );
    }

    #[test]
    fn a_launch_file_goes_with_its_owner() {
        let dir = std::env::temp_dir().join(format!("agora-gc-launch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("agent-x");
        std::fs::write(&p, "x").unwrap();
        let file = LaunchFile::new(p.clone());
        assert_eq!(file.path(), p);
        drop(file);
        assert!(!p.exists());
        // One removed already is not an error.
        drop(LaunchFile::new(p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6584 step 5: an earlier node's file is taken over only by the name and folder this node writes, and its removal never
    /// follows a link, also one put in its place (or in place of its folder) after the check.
    #[cfg(unix)]
    #[test]
    fn a_taken_over_launch_file_is_only_ever_the_nodes_own() {
        use std::os::unix::fs::symlink;
        // The real path, as a launch names its file (`/tmp` is a link on macOS).
        let base = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-gc-take-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        let outside = base.join("outside");
        std::fs::create_dir_all(directory(&data)).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let name = format!("agent-{}", "0123456789abcdef".repeat(2));
        let own = directory(&data).join(&name);
        let precious = outside.join(&name);
        std::fs::write(&precious, "keep").unwrap();
        // The node's own file: taken, and removed with its companions when dropped.
        std::fs::write(&own, "x").unwrap();
        for c in companions(&own) {
            std::fs::write(c, "x").unwrap();
        }
        let file = LaunchFile::take_over(&data, &own).expect("its own file");
        drop(file);
        assert!(!own.exists());
        assert!(companions(&own).iter().all(|c| !c.exists()));
        // Not taken: a missing file, another name, another folder, a path that goes up and back, a link in its place.
        assert!(LaunchFile::take_over(&data, &own).is_none());
        for bad in [
            directory(&data).join("agent-x"),
            directory(&data).join(format!("agent-{}", "0123456789ABCDEF".repeat(2))),
            directory(&data).join(format!("other-{}", "0123456789abcdef".repeat(2))),
            precious.clone(),
            directory(&data).join("..").join("git-config").join(&name),
        ] {
            if let Some(parent) = bad.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&bad, "x");
            assert!(LaunchFile::take_over(&data, &bad).is_none(), "{bad:?}");
        }
        std::fs::remove_file(directory(&data).join("agent-x")).unwrap();
        // (The path that goes up and back wrote the node's own name, and the loop wrote the outside file too.)
        std::fs::remove_file(&own).unwrap();
        std::fs::write(&precious, "keep").unwrap();
        symlink(&precious, &own).unwrap();
        assert!(LaunchFile::take_over(&data, &own).is_none());
        std::fs::remove_file(&own).unwrap();
        // Swapped for a link after the check: the link is not the file taken, so it stays, and what it points at too.
        std::fs::write(&own, "x").unwrap();
        let file = LaunchFile::take_over(&data, &own).expect("its own file");
        std::fs::remove_file(&own).unwrap();
        symlink(&precious, &own).unwrap();
        drop(file);
        assert!(std::fs::symlink_metadata(&own)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep");
        std::fs::remove_file(&own).unwrap();
        // agent-246: replaced by another regular file (and a companion by another) after the check: neither is removed.
        std::fs::write(&own, "x").unwrap();
        let ignore = companions(&own)[0].clone();
        std::fs::write(&ignore, "x").unwrap();
        let file = LaunchFile::take_over(&data, &own).expect("its own file");
        for p in [&own, &ignore] {
            std::fs::remove_file(p).unwrap();
            std::fs::write(p, "someone else's").unwrap();
        }
        drop(file);
        for p in [&own, &ignore] {
            assert_eq!(
                std::fs::read_to_string(p).unwrap(),
                "someone else's",
                "{p:?}"
            );
            std::fs::remove_file(p).unwrap();
        }
        // Its folder swapped for a link to another folder after the check: nothing is removed there (the file taken goes from the
        // folder held, where it now is).
        std::fs::write(&own, "x").unwrap();
        let file = LaunchFile::take_over(&data, &own).expect("its own file");
        std::fs::rename(directory(&data), base.join("moved")).unwrap();
        symlink(&outside, directory(&data)).unwrap();
        drop(file);
        assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep");
        assert!(!base.join("moved").join(&name).exists());
        // And a folder that is a link is refused at the check too.
        assert!(LaunchFile::take_over(&data, &own).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// t-2847: the TLS line is the node's own fixed value, written only where the platform names a library.
    #[test]
    fn the_tls_section_names_the_library_or_is_empty() {
        assert_eq!(
            tls_section(Some("openssl")),
            "[http]\n\tsslBackend = openssl\n"
        );
        assert_eq!(tls_section(None), "");
    }

    #[test]
    fn writing_replaces_a_link_and_the_old_text() {
        let dir = std::env::temp_dir().join(format!("agora-gc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let wt = dir.join("agent-9");
        std::fs::create_dir_all(&wt).unwrap();
        let p = dir.join("agent-9.gitconfig");
        let victim = dir.join("victim");
        std::fs::write(&victim, "keep").unwrap();
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&p);
            std::os::unix::fs::symlink(&victim, &p).unwrap();
        }
        let written = write_to(&p, &pairs(&[("user.name", "A")]), None).unwrap();
        assert_eq!(written, p);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            format!(
                "[user]\n\tname = \"A\"\n{}",
                tls_section(agora_platform::CONFINED_GIT_SSL_BACKEND)
            )
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&p);
    }
}
