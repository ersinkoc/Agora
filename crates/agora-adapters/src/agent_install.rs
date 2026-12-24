//! ADR-0087 rung 3: installing ONE agent program from a signed list, with the installer kind `binary-download`, on the machine the
//! owner is typing at. The list is already verified (`agent_packages`); this module plans the action, downloads, checks, puts the
//! program in `<AGORA_HOME>/agents/<name>/<version>/`, runs the entry's `verify`, and only then moves the launcher in
//! `<AGORA_HOME>/agents/bin/`. Nothing is written to the live place until every check passed, and a failure leaves the old launcher.
//!
//! What this is not: no hub, no protocol message, no signed device approval (rung 4: the owner types the agent name here), no
//! other installer kind, and no `.zip`: an entry with `cmd` (a program inside an archive) is read from a `.tar.gz` by the bounded
//! reader of [`crate::archive`], and any other archive is refused with `agent.install.unsupported_format`. The network and the signature
//! tool are behind small traits so the tests run the real hash, signature, switch and rollback logic against a fake agent without
//! a network; the command line always passes the strict implementations ([`SystemResolver`], [`CurlFetcher`], [`SshKeygen`]).
//! The address rules apply to whatever resolver is passed, so a fake resolver cannot be used to skip them.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agora_platform::{ConfinedDir, EntryKind};
use sha2::{Digest, Sha256};

use crate::agent_packages::{AgentList, Installer, ListError, Verify};
use crate::package::valid_name;

/// Largest download, the largest signature file, and how long `verify` may run.
pub const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_SIGNATURE_BYTES: u64 = 64 * 1024;
pub const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);
/// Seconds one download may take.
pub const DOWNLOAD_SECS: u64 = 600;

/// The stable result codes of ADR-0087 item 10 (`agent.install.*`), plus the few this rung needs that the ADR does not list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    IndexInvalid,
    NotApproved,
    DownloadFailed,
    ChecksumMismatch,
    SignatureInvalid,
    DiskFull,
    VerifyFailed,
    Timeout,
    UnsupportedPlatform,
    InProgress,
    Revoked,
    /// The entry's version is lower than the installed one and the owner did not confirm going back (ADR-0087 item 9).
    Downgrade,
    /// The download is an archive this rung does not read (`zip`, `archive`) or refuses (`archive_*`, [`crate::archive`]), or the
    /// entry cannot be installed as one plain program.
    UnsupportedFormat,
    /// The list has no `binary-download` entry of that name.
    NotOffered,
    /// `curl` or `ssh-keygen` is not installed.
    ToolMissing,
    /// Any other file system failure.
    IoFailed,
    /// The agent is named `bin`, or another agent already owns the launcher name.
    Conflict,
    /// ADR-0142 item 4: the plan made again under the install lock is not the one the person signed.
    ApprovalMismatch,
}

impl Code {
    pub fn code(self) -> &'static str {
        match self {
            Code::IndexInvalid => "agent.install.index_invalid",
            Code::NotApproved => "agent.install.not_approved",
            Code::DownloadFailed => "agent.install.download_failed",
            Code::ChecksumMismatch => "agent.install.checksum_mismatch",
            Code::SignatureInvalid => "agent.install.signature_invalid",
            Code::DiskFull => "agent.install.disk_full",
            Code::VerifyFailed => "agent.install.verify_failed",
            Code::Timeout => "agent.install.timeout",
            Code::UnsupportedPlatform => "agent.install.unsupported_platform",
            Code::InProgress => "agent.install.in_progress",
            Code::Revoked => "agent.install.revoked",
            Code::Downgrade => "agent.install.downgrade",
            Code::UnsupportedFormat => "agent.install.unsupported_format",
            Code::NotOffered => "agent.install.not_offered",
            Code::ToolMissing => "agent.install.tool_missing",
            Code::IoFailed => "agent.install.io_failed",
            Code::Conflict => "agent.install.conflict",
            Code::ApprovalMismatch => "agent.install.approval_mismatch",
        }
    }
}

/// A failed install: the code and a short machine token (`blocked_address`, `too_large`, `no_match`, ...), never user text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallError {
    pub code: Code,
    pub detail: String,
}

fn err<T>(code: Code, detail: impl Into<String>) -> Result<T, InstallError> {
    Err(InstallError {
        code,
        detail: detail.into(),
    })
}

fn io_err(e: &io::Error) -> InstallError {
    InstallError {
        code: if e.kind() == io::ErrorKind::StorageFull {
            Code::DiskFull
        } else {
            Code::IoFailed
        },
        detail: io_detail(e),
    }
}

/// The detail of an I/O failure: the kind of error, with the system's error number when the kind alone does not say what it was
/// (for example `uncategorized_32` for a Windows error the standard library gives no kind).
fn io_detail(e: &io::Error) -> String {
    let kind = format!("{:?}", e.kind()).to_ascii_lowercase();
    match e.raw_os_error() {
        Some(n) if kind == "uncategorized" || kind == "other" => format!("{kind}_{n}"),
        _ => kind,
    }
}

// ---- the plan ------------------------------------------------------------------------------------------------------------

/// How the entry's version compares with what is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Fresh,
    Upgrade,
    /// Already installed: nothing to do.
    Same,
    /// Lower than installed: needs the owner's separate confirmation.
    Downgrade,
}

/// The exact action, from the entry and the node's own state: everything the owner is shown before typing the name.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub name: String,
    pub display: String,
    pub version: String,
    pub platform: String,
    pub url: String,
    pub host: String,
    pub port: u16,
    pub sha256: String,
    pub publisher: String,
    pub publisher_key: String,
    /// The detached signature's address and the name of the key the entry trusts for it.
    pub signature: Option<(String, String)>,
    /// `<AGORA_HOME>/agents/<name>/<version>`.
    pub target_dir: PathBuf,
    /// The file name of the program (the one `provides` name, with `.exe` on Windows).
    pub exe: String,
    pub verify_args: Vec<String>,
    pub verify_pattern: String,
    pub installed: Option<String>,
    pub change: Change,
    /// The program's path inside the downloaded `.tar.gz` (the entry's `cmd`), or `None` when the download is the program itself.
    pub archive: Option<String>,
    /// ADR-0142 Amendment C: an `archive-tree` entry's folder of files, written whole into the version folder; `None` for one program.
    pub tree: Option<TreePlan>,
    /// ADR-0142 Amendment A: going back to a version this machine keeps: a re-link of `target_dir`, no download (`url` empty, `sha256`
    /// the kept program's as read when planned). Only [`plan_version`] sets it ([`Plan::is_kept`]).
    kept: bool,
    verify: Verify,
}

/// ADR-0142 Amendment C: what a tree plan writes: every listed file under the archive's `root`, into the version folder at its own
/// relative path, the `entrypoint` being the program run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreePlan {
    pub root: String,
    pub entrypoint: String,
    pub files: Vec<crate::agent_packages::TreeFile>,
}

/// ADR-0142 Amendment C: the record in a tree's version folder naming its entrypoint (relative, `/`-separated): what the launcher
/// resolves to and what the node starts.
pub const ENTRYPOINT_RECORD: &str = ".agora-entrypoint";

impl Plan {
    /// Whether this plan is a re-link of a version the machine keeps (ADR-0142 Amendment A), not a download.
    pub fn is_kept(&self) -> bool {
        self.kept
    }

    /// The program's path inside the version folder: the one program at its top, or a tree's entrypoint.
    pub fn program_rel(&self) -> PathBuf {
        match &self.tree {
            Some(t) => t.entrypoint.split('/').collect(),
            None => PathBuf::from(&self.exe),
        }
    }
}

/// `<AGORA_HOME>/agents`.
pub fn agents_dir(home: &Path) -> PathBuf {
    home.join("agents")
}

/// Plans the install of `name` for `platform` (`agora_platform::platform_key()`), refusing what cannot be acted on.
pub fn plan(
    list: &AgentList,
    name: &str,
    platform: &str,
    home: &Path,
) -> Result<Plan, InstallError> {
    let offered = list.offer(name).map_err(|e| match e {
        ListError::Revoked(p) => InstallError {
            code: Code::Revoked,
            detail: p,
        },
        _ => InstallError {
            code: Code::NotOffered,
            detail: "unknown_name".into(),
        },
    })?;
    // One program from a download, else (ADR-0142 Amendment C) a tree: as before when an entry of each kind is listed.
    let binary = offered.iter().find_map(|e| match &e.installer {
        Installer::BinaryDownload { platforms } => Some((*e, platforms)),
        _ => None,
    });
    let tree = offered.iter().find_map(|e| match &e.installer {
        Installer::ArchiveTree { platforms } => Some((*e, platforms)),
        _ => None,
    });
    if binary.is_none() {
        if let Some((entry, platforms)) = tree {
            return plan_tree(list, entry, platforms, platform, home);
        }
    }
    let Some((entry, platforms)) = binary else {
        return err(Code::NotOffered, "no_binary_download");
    };
    let Some(download) = platforms.get(platform) else {
        return err(Code::UnsupportedPlatform, platform);
    };
    // A program inside an archive: only a `.tar.gz` is read so far (`crate::archive`); a `.zip` waits for its reader.
    let archive = match &download.cmd {
        None => None,
        Some(cmd) if crate::archive::is_tar_gz(&download.url) => Some(cmd.clone()),
        Some(_)
            if download
                .url
                .to_ascii_lowercase()
                .split(['?', '#'])
                .next()
                .is_some_and(|u| u.ends_with(".zip")) =>
        {
            return err(Code::UnsupportedFormat, "zip");
        }
        Some(_) => return err(Code::UnsupportedFormat, "archive"),
    };
    let [program] = entry.provides.as_slice() else {
        return err(Code::UnsupportedFormat, "one_program_per_download");
    };
    let (host, port) = split_url(&download.url)?;
    let exe = exe_name(program);
    check_names(home, &entry.name, &exe)?;
    let publisher_key = list
        .publishers
        .iter()
        .find(|p| p.id == entry.publisher)
        .map(|p| p.key.clone())
        .unwrap_or_default();
    let installed = installed_version(home, name);
    let change = match installed.as_deref() {
        None => Change::Fresh,
        Some(v) => match compare_versions(&entry.version, v) {
            Ordering::Greater => Change::Upgrade,
            Ordering::Equal => Change::Same,
            Ordering::Less => Change::Downgrade,
        },
    };
    Ok(Plan {
        name: entry.name.clone(),
        display: entry.display.clone(),
        version: entry.version.clone(),
        platform: platform.to_string(),
        url: download.url.clone(),
        host,
        port,
        sha256: download.sha256.clone(),
        publisher: entry.publisher.clone(),
        publisher_key,
        signature: download.signature.clone(),
        target_dir: agents_dir(home).join(&entry.name).join(&entry.version),
        exe,
        verify_args: entry.verify.args.clone(),
        verify_pattern: entry.verify.pattern().to_string(),
        installed,
        change,
        archive,
        tree: None,
        kept: false,
        verify: entry.verify.clone(),
    })
}

/// ADR-0142 Amendment C: the plan of an `archive-tree` entry for `platform`: its download, root, files and entrypoint, the launcher
/// named after the entrypoint's file (the entry's one `provides`, `.exe` on Windows, as the list holds it).
fn plan_tree(
    list: &AgentList,
    entry: &crate::agent_packages::AgentPackage,
    platforms: &std::collections::BTreeMap<String, crate::agent_packages::Tree>,
    platform: &str,
    home: &Path,
) -> Result<Plan, InstallError> {
    let Some(tree) = platforms.get(platform) else {
        return err(Code::UnsupportedPlatform, platform);
    };
    let [program] = entry.provides.as_slice() else {
        return err(Code::UnsupportedFormat, "one_program_per_download");
    };
    let (host, port) = split_url(&tree.url)?;
    let exe = exe_name(program);
    if tree.entrypoint.rsplit('/').next() != Some(exe.as_str()) {
        return err(Code::UnsupportedFormat, "entrypoint");
    }
    check_names(home, &entry.name, &exe)?;
    let publisher_key = list
        .publishers
        .iter()
        .find(|p| p.id == entry.publisher)
        .map(|p| p.key.clone())
        .unwrap_or_default();
    let installed = installed_version(home, &entry.name);
    let change = match installed.as_deref() {
        None => Change::Fresh,
        Some(v) => match compare_versions(&entry.version, v) {
            Ordering::Greater => Change::Upgrade,
            Ordering::Equal => Change::Same,
            Ordering::Less => Change::Downgrade,
        },
    };
    Ok(Plan {
        name: entry.name.clone(),
        display: entry.display.clone(),
        version: entry.version.clone(),
        platform: platform.to_string(),
        url: tree.url.clone(),
        host,
        port,
        sha256: tree.sha256.clone(),
        publisher: entry.publisher.clone(),
        publisher_key,
        signature: tree.signature.clone(),
        target_dir: agents_dir(home).join(&entry.name).join(&entry.version),
        exe,
        verify_args: entry.verify.args.clone(),
        verify_pattern: entry.verify.pattern().to_string(),
        installed,
        change,
        archive: None,
        tree: Some(TreePlan {
            root: tree.root.clone(),
            entrypoint: tree.entrypoint.clone(),
            files: tree.files.clone(),
        }),
        kept: false,
        verify: entry.verify.clone(),
    })
}

/// The plan for `name` at `version` as a window asks it (ADR-0142 items 3 and 6): empty or the list's own version plans from the list;
/// another one only when it is a version this machine keeps ([`kept_versions`]), planned as a re-link ([`Plan::kept`]); anything else
/// is `not_offered` (`version`).
pub fn plan_version(
    list: &AgentList,
    name: &str,
    version: &str,
    platform: &str,
    home: &Path,
) -> Result<Plan, InstallError> {
    let mut plan = plan(list, name, platform, home)?;
    if version.is_empty() || version == plan.version {
        return Ok(plan);
    }
    if !kept_versions_of(list, &plan, home)
        .iter()
        .any(|v| v == version)
    {
        return err(Code::NotOffered, "version");
    }
    plan.sha256 = kept_program_sha256(home, name, version, &plan.exe)?;
    plan.target_dir = agents_dir(home).join(name).join(version);
    plan.version = version.to_string();
    plan.url = String::new();
    plan.host = String::new();
    plan.port = 0;
    plan.signature = None;
    plan.archive = None;
    plan.change = Change::Downgrade;
    plan.kept = true;
    Ok(plan)
}

/// ADR-0142 Amendment A: the versions of `name` this machine keeps that a plan may go back to, newest first: strictly below the
/// installed version, not the list's own one, inside the entry's `range` (none for `pin` or `track`, for an entry not offered here,
/// or with nothing installed), in a folder that passes [`kept_record`] (the owner's own, holding the entry's program and the record its
/// install wrote) installed from the entry's current publisher. The newer release a person went back from is never one: going forward
/// is the list's own version. The list and [`plan_version`] use this one rule.
pub fn kept_versions(list: &AgentList, name: &str, platform: &str, home: &Path) -> Vec<String> {
    match plan(list, name, platform, home) {
        Ok(p) => kept_versions_of(list, &p, home),
        Err(_) => Vec::new(),
    }
}

fn kept_versions_of(list: &AgentList, plan: &Plan, home: &Path) -> Vec<String> {
    // ADR-0142 Amendment C: a tree has no go-back yet; its record names one program's bytes, not a folder's.
    if plan.tree.is_some() {
        return Vec::new();
    }
    let Some(installed) = plan.installed.as_deref() else {
        return Vec::new();
    };
    let Some(policy) = list.offer(&plan.name).ok().and_then(|entries| {
        entries
            .into_iter()
            .find(|e| matches!(e.installer, Installer::BinaryDownload { .. }))
            .map(|e| e.policy.clone())
    }) else {
        return Vec::new();
    };
    let dir = agents_dir(home).join(&plan.name);
    let mut kept: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|v| {
            valid_component_text(v)
                && !v.starts_with('.')
                && v != "current"
                && v != "exe"
                && *v != plan.version
                && compare_versions(v, installed) == Ordering::Less
                && policy.allows_kept(v)
                && kept_record(home, &plan.name, v, &plan.exe).is_some_and(|k| {
                    k.publisher == plan.publisher && k.publisher_key == plan.publisher_key
                })
        })
        .collect();
    kept.sort_by(|a, b| compare_versions(b, a));
    kept
}

/// The record an install writes beside the program in its version folder: who published it (id and key) and the program's SHA-256 as
/// installed.
const ORIGIN: &str = ".agora-origin";
const ORIGIN_HEAD: &str = "agora-origin-v1";

/// What a kept version folder holds: its program (open, a regular file) and the record its install wrote.
struct Kept {
    program: File,
    publisher: String,
    publisher_key: String,
    sha256: String,
}

/// A kept version folder as a go-back trusts it: `agents`, `<name>` and `<name>/<version>` real folders others cannot write to (as
/// [`lookup_installed`] judges the live one), the program a regular file others cannot write to, opened through the folder's own
/// handles (no link followed), and the record of its install. `None` for anything else, also a version installed before records were
/// written (it is not offered).
fn kept_record(home: &Path, name: &str, version: &str, exe: &str) -> Option<Kept> {
    let agents = agents_dir(home);
    let safe_dir = |p: &Path| {
        std::fs::symlink_metadata(p)
            .is_ok_and(|m| m.is_dir() && !agora_platform::others_can_write(&m))
    };
    let folder = agents.join(name).join(version);
    if !safe_dir(&agents) || !safe_dir(&agents.join(name)) || !safe_dir(&folder) {
        return None;
    }
    let dir = ConfinedDir::open_root(&agents)
        .and_then(|root| root.subdir(OsStr::new(name), false))
        .and_then(|d| d.subdir(OsStr::new(version), false))
        .ok()?;
    let program = dir.open_read(OsStr::new(exe)).ok()?;
    let meta = program.metadata().ok()?;
    if !meta.is_file() || agora_platform::others_can_write(&meta) {
        return None;
    }
    let mut text = String::new();
    dir.open_read(OsStr::new(ORIGIN))
        .ok()?
        .take(1024)
        .read_to_string(&mut text)
        .ok()?;
    let mut lines = text.lines();
    if lines.next() != Some(ORIGIN_HEAD) {
        return None;
    }
    let (publisher, publisher_key, sha256) = (
        lines.next()?.to_string(),
        lines.next()?.to_string(),
        lines.next()?.to_string(),
    );
    (sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit())).then_some(Kept {
        program,
        publisher,
        publisher_key,
        sha256,
    })
}

/// SHA-256 of what `reader` gives, bounded as an unpacked download is.
fn sha256_of(mut reader: impl Read) -> Result<String, InstallError> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| io_err(&e))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > crate::archive::MAX_INFLATED_BYTES {
            return err(Code::IoFailed, "too_large");
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// The SHA-256 of a kept version's program ([`kept_record`]), only when it is still the one its install recorded; anything else is
/// `not_offered` (`version`).
fn kept_program_sha256(
    home: &Path,
    name: &str,
    version: &str,
    exe: &str,
) -> Result<String, InstallError> {
    let missing = || InstallError {
        code: Code::NotOffered,
        detail: "version".into(),
    };
    let kept = kept_record(home, name, version, exe).ok_or_else(missing)?;
    let sha = sha256_of(&kept.program)?;
    if sha != kept.sha256 {
        return Err(missing());
    }
    Ok(sha)
}

fn exe_name(program: &str) -> String {
    let suffix = agora_platform::EXECUTABLE_SUFFIX;
    if suffix.is_empty() || program.to_ascii_lowercase().ends_with(suffix) {
        program.to_string()
    } else {
        format!("{program}{suffix}")
    }
}

/// Semantic-version order: `major.minor.patch` as numbers; a release is above its own pre-release; pre-release identifiers
/// (split on `.`) compare one by one, numbers as numbers and below words, words as text, and the shorter list is lower when the
/// rest is equal (`rc.2` < `rc.10`, `1.0.0-1` < `1.0.0-alpha`). Build metadata (`+...`) is ignored.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> (Vec<u64>, Option<&str>) {
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        (
            core.split('.').map(|n| n.parse().unwrap_or(0)).collect(),
            pre,
        )
    }
    fn ident(a: &str, b: &str) -> Ordering {
        let num = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        match (num(a), num(b)) {
            (true, true) => {
                let (x, y) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
                x.len().cmp(&y.len()).then_with(|| x.cmp(y))
            }
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => a.cmp(b),
        }
    }
    let ((na, pa), (nb, pb)) = (split(a), split(b));
    na.cmp(&nb).then_with(|| match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => {
            let (mut x, mut y) = (x.split('.'), y.split('.'));
            loop {
                match (x.next(), y.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(p), Some(q)) => match ident(p, q) {
                        Ordering::Equal => {}
                        o => return o,
                    },
                }
            }
        }
    })
}

/// The version `agora` installed last for `name` (the `current` file beside its version folders), if any.
pub fn installed_version(home: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(agents_dir(home).join(name).join("current")).ok()?;
    let v = text.trim();
    (!v.is_empty() && valid_component_text(v)).then(|| v.to_string())
}

fn valid_component_text(v: &str) -> bool {
    !v.is_empty()
        && v != "."
        && v != ".."
        && v.len() <= 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

// ---- approval ------------------------------------------------------------------------------------------------------------

/// Proof that the owner typed the agent's name on this machine. It can only be made by [`Approval::typed`], and [`install`]
/// takes one, so nothing installs without it.
#[derive(Debug)]
pub struct Approval(());

impl Approval {
    /// `typed` is what the owner typed for the name (only the line ending is ignored: the name must be exact). Going to a lower
    /// version than the installed one also needs `go_back` to be the version, typed separately.
    pub fn typed(plan: &Plan, typed: &str, go_back: Option<&str>) -> Result<Self, InstallError> {
        let typed = typed.trim_end_matches(['\r', '\n']);
        if typed != plan.name {
            return err(Code::NotApproved, "name_differs");
        }
        if plan.change == Change::Downgrade {
            match go_back.map(|g| g.trim_end_matches(['\r', '\n'])) {
                Some(v) if v == plan.version => {}
                Some(_) => return err(Code::NotApproved, "version_differs"),
                None => return err(Code::Downgrade, plan.installed.clone().unwrap_or_default()),
            }
        }
        Ok(Self(()))
    }
}

/// ADR-0142 item 3: the exact action of `plan` on node `node_id` from the signed list of version `list_version`, as the window shows it
/// and the person signs its hash (`agora_protocol::agent_install::action_bytes`). Every field comes from the node's own plan.
pub fn action(
    plan: &Plan,
    node_id: &str,
    list_version: u64,
) -> agora_protocol::v1::AgentInstallAction {
    use agora_protocol::v1::AgentInstallChange as C;
    agora_protocol::v1::AgentInstallAction {
        node_id: node_id.to_string(),
        name: plan.name.clone(),
        display: plan.display.clone(),
        version: plan.version.clone(),
        installed_version: plan.installed.clone().unwrap_or_default(),
        change: match plan.change {
            Change::Fresh => C::Fresh,
            Change::Upgrade => C::Upgrade,
            Change::Same => C::Same,
            Change::Downgrade => C::GoBack,
        }
        .into(),
        installer: match (&plan.tree, plan.kept) {
            (_, true) => "kept",
            (Some(_), false) => agora_protocol::agent_install::ARCHIVE_TREE,
            (None, false) => "binary-download",
        }
        .into(),
        platform: plan.platform.clone(),
        url: plan.url.clone(),
        sha256: plan.sha256.clone(),
        archive_path: plan.archive.clone().unwrap_or_default(),
        publisher: plan.publisher.clone(),
        publisher_key: plan.publisher_key.clone(),
        signature_key: plan
            .signature
            .as_ref()
            .map(|(_, key)| key.clone())
            .unwrap_or_default(),
        target_dir: plan.target_dir.display().to_string(),
        launcher: plan.exe.clone(),
        list_version,
        verify_args: plan.verify_args.clone(),
        // ADR-0142 Amendment C: a tree plan's folder and files, every one bound into the action's bytes; none for one program.
        archive_root: plan
            .tree
            .as_ref()
            .map(|t| t.root.clone())
            .unwrap_or_default(),
        files: plan
            .tree
            .iter()
            .flat_map(|t| &t.files)
            .map(|f| agora_protocol::v1::AgentInstallFile {
                path: f.path.clone(),
                exec: f.exec,
            })
            .collect(),
    }
}

/// SHA-256 of [`action`]'s bytes: what the person's signature names (`action_hash`).
pub fn action_hash(plan: &Plan, node_id: &str, list_version: u64) -> [u8; 32] {
    Sha256::digest(agora_protocol::agent_install::action_bytes(&action(
        plan,
        node_id,
        list_version,
    )))
    .into()
}

impl Approval {
    /// ADR-0142 item 4: a person's device signed `approved_hash` for this node (the caller verified the signature, its device, its
    /// expiry and its nonce). It approves `plan` only when the node's own plan hashes to exactly that; one byte of difference (the
    /// list, the installed version, another install) is `approval_mismatch`. Going back (ADR-0142 item 6, ADR-0087 item 9: never by
    /// accident) is approved only when the request named that older version itself (`go_back`) and the signed action says `GO_BACK`
    /// (its change is in the hash); a plan lower than what is installed that was not asked for by its version is `downgrade`.
    pub fn signed(
        plan: &Plan,
        node_id: &str,
        list_version: u64,
        approved_hash: &[u8],
        go_back: bool,
    ) -> Result<Self, InstallError> {
        if plan.change == Change::Downgrade && !go_back {
            return err(Code::Downgrade, plan.installed.clone().unwrap_or_default());
        }
        // ADR-0142 Amendment C: the installer chooses the bytes' domain, so tree fields agree with it or nothing is approved.
        if !agora_protocol::agent_install::tree_fields_agree(&action(plan, node_id, list_version)) {
            return err(Code::ApprovalMismatch, "tree_fields");
        }
        if action_hash(plan, node_id, list_version).as_slice() != approved_hash {
            return err(Code::ApprovalMismatch, "action_hash");
        }
        Ok(Self(()))
    }
}

// ---- the node's own list (ADR-0142) -------------------------------------------------------------------------------------

/// Where the owner's signed list lives for the node (`agora agent source add FILE` writes it; ADR-0142 Consequences): read by the node
/// with no person typing, never written from the hub.
pub fn source_path(home: &Path) -> PathBuf {
    home.join("agent-list.json")
}

/// The file holding the root key the list must be signed by (`agora agent install --root-key` defaults to it too).
pub fn root_key_path(home: &Path) -> PathBuf {
    home.join("agent-list-root-key")
}

/// The most of a root-key file that is read: 64 hex characters and a line ending, with room for surrounding whitespace.
pub const MAX_ROOT_KEY_FILE_BYTES: usize = 4096;

/// The root key in `file` (64 hex characters and whitespace), read with a bound: one byte past it is read so a longer file is
/// refused before trimming, never cut into a key (F31). `None`: missing, unreadable, too long or empty.
pub fn read_root_key(file: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(file)
        .and_then(|f| {
            f.take(MAX_ROOT_KEY_FILE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .ok()?;
    if bytes.len() > MAX_ROOT_KEY_FILE_BYTES {
        return None;
    }
    let t = String::from_utf8(bytes).ok()?;
    Some(t.trim().to_string()).filter(|t| !t.is_empty())
}

/// A list that does not open, as `agent.install.index_invalid` with a stable detail word.
pub fn list_error(e: &ListError) -> InstallError {
    use crate::registry::RegistryError;
    let detail = match e {
        ListError::Signed(RegistryError::BadSignature) => "signature".to_string(),
        ListError::Signed(RegistryError::Expired) => "expired".into(),
        ListError::Signed(RegistryError::Rollback { .. }) => "rollback".into(),
        ListError::Signed(_) => "malformed".into(),
        ListError::TooLarge => "too_large".into(),
        ListError::Entry { reason, .. } => reason.code().into(),
        ListError::Duplicate { .. } => "duplicate".into(),
        ListError::UnknownPublisher(_) => "unknown_publisher".into(),
        ListError::Future { .. } => "future".into(),
        ListError::Revoked(_) | ListError::NotOffered(_) => "unexpected".into(),
    };
    InstallError {
        code: Code::IndexInvalid,
        detail,
    }
}

/// The text of a list file, at most [`crate::agent_packages::MAX_LIST_BYTES`]: one byte past the cap is read, so an oversize or
/// endless file is refused as too large, never read into memory (F31).
pub fn read_list_text(file: &Path) -> Result<String, InstallError> {
    let unreadable = || InstallError {
        code: Code::IndexInvalid,
        detail: "unreadable".into(),
    };
    let cap = crate::agent_packages::MAX_LIST_BYTES;
    let mut bytes = Vec::new();
    File::open(file)
        .and_then(|f| f.take(cap as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| unreadable())?;
    if bytes.len() > cap {
        return Err(list_error(&ListError::TooLarge));
    }
    String::from_utf8(bytes).map_err(|_| unreadable())
}

/// Opens list `text` with root key `root` at `now_ms`: signed, unexpired, and not older than the newest list this machine accepted
/// (a state file that is there but cannot be read refuses every list, #923). The accepted version becomes the newest seen.
pub fn open_list(
    home: &Path,
    text: &str,
    root: &str,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    let seen = last_seen_version(home)?;
    let list =
        crate::agent_packages::verify_list(text, root, now_ms, seen).map_err(|e| list_error(&e))?;
    remember_list_version(home, list.version)?;
    Ok(list)
}

/// The node's own list ([`source_path`]), opened with the root key in [`root_key_path`]. `index_invalid` with `no_list` when the
/// owner never added one, `no_root_key` without a key.
pub fn load_source(home: &Path, now_ms: u64) -> Result<AgentList, InstallError> {
    let path = source_path(home);
    // Only a plain file, never one reached through a link: the same test as the node's offer of the capability.
    match std::fs::symlink_metadata(&path) {
        Err(_) => return err(Code::IndexInvalid, "no_list"),
        Ok(m) if !m.is_file() => return err(Code::IndexInvalid, "not_a_file"),
        Ok(_) => {}
    }
    let root = read_root_key(&root_key_path(home)).ok_or(InstallError {
        code: Code::IndexInvalid,
        detail: "no_root_key".into(),
    })?;
    let text = read_list_text(&path)?;
    open_list(home, &text, &root, now_ms)
}

/// `agora agent source add FILE` (ADR-0142): verifies the list in `file` with the machine's root key, then keeps it as the node's own
/// list ([`source_path`]), owner-only and replaced atomically. A list that does not open (signature, expiry, an older version than
/// this machine accepted) is refused and nothing changes.
pub fn add_source(home: &Path, file: &Path, now_ms: u64) -> Result<AgentList, InstallError> {
    let root = read_root_key(&root_key_path(home)).ok_or(InstallError {
        code: Code::IndexInvalid,
        detail: "no_root_key".into(),
    })?;
    let text = read_list_text(file)?;
    let list = open_list(home, &text, &root, now_ms)?;
    agora_platform::write_private(&source_path(home), text.as_bytes()).map_err(|e| io_err(&e))?;
    Ok(list)
}

// ---- the first-party list (ADR-0142 Amendment B) -------------------------------------------------------------------------

/// Where the node keeps the first-party list it took from a release (`agora update`) or its hub: one file holding the payload and
/// its signature together (`{"payload": "...", "sshsig": "..."}`), so the two are replaced at once and can never come from two lists.
/// Only written after the list opened under the release key (`keep_first_party`).
pub fn first_party_path(home: &Path) -> PathBuf {
    home.join("agent-list-first-party.json")
}

/// `<AGORA_HOME>/agents/first-party-list-state.json`: the newest first-party list version this machine accepted.
pub fn first_party_state_path(home: &Path) -> PathBuf {
    agents_dir(home).join(FIRST_PARTY_STATE_NAME)
}

/// The kept file: the payload's bound and the signature's, with room for the JSON around them.
const MAX_FIRST_PARTY_FILE: usize =
    2 * crate::agent_packages::MAX_LIST_BYTES + agora_protocol::sshsig::MAX_SIGNATURE_TEXT;

/// A kept signed list: its payload and its signature, in one file so the two are replaced at once (the first-party agent list, the
/// detection-rule list).
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct SignedFile {
    payload: String,
    sshsig: String,
}

/// Checks the first-party list `payload` with its signature `sig` under the release key `key` at `now_ms`: signed under the list's
/// namespace, unexpired, its version not ahead of the clock, every entry valid, and not older than the newest first-party list this
/// machine accepted (its own record; a record that cannot be read refuses every first-party list, #923). Writes nothing.
fn check_first_party(
    which: FirstParty,
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    let seen = read_list_state(agora_platform::open_read_no_follow(
        &agents_dir(home).join(which.state()),
    ))?;
    match which {
        FirstParty::One => {
            crate::agent_packages::verify_first_party_list(payload, sig, key, now_ms, seen)
        }
        FirstParty::Two => {
            crate::agent_packages::verify_first_party_list_2(payload, sig, key, now_ms, seen)
        }
    }
    .map_err(|e| list_error(&e))
}

/// ADR-0142 Amendment C: which of a release's two first-party lists: `agora-agent-list.json`, or the second (format 2, which may hold
/// trees), each kept in its own file with its own version record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstParty {
    One,
    Two,
}

impl FirstParty {
    /// Its version record's name in `<AGORA_HOME>/agents`.
    fn state(self) -> &'static str {
        match self {
            FirstParty::One => FIRST_PARTY_STATE_NAME,
            FirstParty::Two => FIRST_PARTY_2_STATE_NAME,
        }
    }

    /// Where the node keeps it.
    pub fn path(self, home: &Path) -> PathBuf {
        match self {
            FirstParty::One => first_party_path(home),
            FirstParty::Two => home.join("agent-list-first-party-2.json"),
        }
    }
}

/// ADR-0142 Amendment C: the second list's version record, under the rules of the first's.
const FIRST_PARTY_2_STATE_NAME: &str = "first-party-list-2-state.json";

/// Opens the first-party list ([`check_first_party`]); the accepted version becomes the newest seen.
pub fn open_first_party(
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    open_first_party_of(FirstParty::One, home, payload, sig, key, now_ms)
}

/// [`open_first_party`] for `which` list.
pub fn open_first_party_of(
    which: FirstParty,
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    let list = check_first_party(which, home, payload, sig, key, now_ms)?;
    remember_list_version_with(home, which.state(), list.version, &|| {})?;
    Ok(list)
}

/// Keeps a first-party list the node was handed (a release's two files, or its hub's copy): only when it opens
/// ([`check_first_party`]), so a list that is unsigned, signed by another key or for another use, expired, ahead of the clock,
/// malformed or older than the one kept is refused and the kept one stays as it was. The install lock covers the version check,
/// the durable file write and the version record. A failed write leaves the record where it was. If recording the new version fails,
/// the preceding file is put back before releasing the lock.
pub fn keep_first_party(
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    keep_first_party_with(FirstParty::One, home, payload, sig, key, now_ms, || {})
}

/// ADR-0142 Amendment C: [`keep_first_party`] for the second list, in its own file and under its own version record.
pub fn keep_first_party_2(
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    keep_first_party_with(FirstParty::Two, home, payload, sig, key, now_ms, || {})
}

fn keep_first_party_with(
    which: FirstParty,
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
    written: impl FnOnce(),
) -> Result<AgentList, InstallError> {
    let list = check_first_party(which, home, payload, sig, key, now_ms)?;
    keep_signed(
        home,
        &which.path(home),
        MAX_FIRST_PARTY_FILE,
        which.state(),
        payload,
        sig,
        list.version,
        written,
    )?;
    Ok(list)
}

/// Writes `payload` and `sig` as the signed list kept at `path`, whose version `version` the record `state` then holds. The caller
/// opened the list already; under the install lock the record is read again, so a list checked against an older record is refused
/// when a newer one was recorded meanwhile. A failed write leaves the record where it was. If recording the new version fails, the
/// preceding file is put back before the lock is let go.
#[allow(clippy::too_many_arguments)]
fn keep_signed(
    home: &Path,
    path: &Path,
    max_file: usize,
    state: &str,
    payload: &str,
    sig: &str,
    version: u64,
    written: impl FnOnce(),
) -> Result<(), InstallError> {
    let file = serde_json::to_string(&SignedFile {
        payload: payload.to_string(),
        sshsig: sig.to_string(),
    })
    .map_err(|_| InstallError {
        code: Code::IndexInvalid,
        detail: "malformed".into(),
    })?;
    let (root, agents) = open_agents(home)?;
    let _lock = Lock::acquire(&root, &agents)?;
    let seen = read_held_list_state(&root, state)?;
    rolled_back(seen, version)?;
    let before = read_signed(path, max_file).ok();
    agora_platform::write_private_durable(path, file.as_bytes()).map_err(|e| io_err(&e))?;
    written();
    let record = if version == seen {
        Ok(())
    } else {
        replace_held_list_state(&root, state, version)
    };
    if let Err(e) = record {
        // Best effort: the list kept before, or none, as it was.
        let _ = match before {
            Some(b) => serde_json::to_string(&b)
                .map_err(io::Error::other)
                .and_then(|t| agora_platform::write_private(path, t.as_bytes())),
            None => std::fs::remove_file(path),
        };
        return Err(io_err(&e));
    }
    Ok(())
}

/// The signed list kept at `path`, read as it is (not yet checked): `index_invalid` with `no_list` when none is kept, `not_a_file`
/// for anything but a plain file (never one reached through a link), `unreadable`, `too_large` (more than `max_file` bytes) or
/// `malformed`.
fn read_signed(path: &Path, max_file: usize) -> Result<SignedFile, InstallError> {
    let unreadable = || InstallError {
        code: Code::IndexInvalid,
        detail: "unreadable".into(),
    };
    let file = match agora_platform::open_read_no_follow(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return err(Code::IndexInvalid, "no_list"),
        Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) => {
            return err(Code::IndexInvalid, "not_a_file")
        }
        Err(_) => return Err(unreadable()),
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return err(Code::IndexInvalid, "not_a_file");
    }
    let mut bytes = Vec::new();
    file.take(max_file as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    if bytes.len() > max_file {
        return Err(list_error(&ListError::TooLarge));
    }
    serde_json::from_slice(&bytes).map_err(|_| InstallError {
        code: Code::IndexInvalid,
        detail: "malformed".into(),
    })
}

/// The kept first-party file ([`read_signed`]).
fn read_first_party(which: FirstParty, home: &Path) -> Result<SignedFile, InstallError> {
    read_signed(&which.path(home), MAX_FIRST_PARTY_FILE)
}

/// The kept first-party list, opened again under `key` at `now_ms` (as every use opens it, so one that expired or whose record moved
/// past it is refused): `index_invalid` with `no_list` when none is kept.
pub fn load_first_party(
    home: &Path,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    load_first_party_of(FirstParty::One, home, key, now_ms)
}

/// [`load_first_party`] for `which` list.
pub fn load_first_party_of(
    which: FirstParty,
    home: &Path,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    let kept = read_first_party(which, home)?;
    open_first_party_of(which, home, &kept.payload, &kept.sshsig, key, now_ms)
}

/// The kept first-party list checked as [`load_first_party`] checks it, but read only: nothing is written, not even the record
/// (`agora doctor`).
pub fn peek_first_party(
    home: &Path,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    peek_first_party_of(FirstParty::One, home, key, now_ms)
}

/// [`peek_first_party`] for `which` list.
pub fn peek_first_party_of(
    which: FirstParty,
    home: &Path,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    let kept = read_first_party(which, home)?;
    check_first_party(which, home, &kept.payload, &kept.sshsig, key, now_ms)
}

// ---- the detection-rule list (ADR-0117 Amendment A) ----------------------------------------------------------------------

/// Where the node keeps the detection-rule list (`crate::rules_update`) it took from a release or its hub, payload and signature in
/// one file as the first-party list is. Only written after the list opened under the release key ([`keep_rules_list`]), and only
/// on a node whose policy says `manifests.updates = on`: `agora_node::manifests::rule_updates` is the one place that checks it, and every
/// keeper and reader of this list goes through it.
pub fn rules_list_path(home: &Path) -> PathBuf {
    home.join("detection-rules.json")
}

/// `<AGORA_HOME>/agents/detection-rules-state.json`: the newest rule list version this machine accepted.
pub fn rules_list_state_path(home: &Path) -> PathBuf {
    agents_dir(home).join(RULES_LIST_STATE_NAME)
}

/// ADR-0117 Amendment A point 2: the rule list's own record, kept and checked as the first-party list's is, and separate from it.
const RULES_LIST_STATE_NAME: &str = "detection-rules-state.json";

const MAX_RULES_LIST_FILE: usize =
    2 * crate::rules_update::MAX_RULES_LIST_BYTES + agora_protocol::sshsig::MAX_SIGNATURE_TEXT;

/// A rule list that does not open, as `agent.install.index_invalid` with the detail word the first-party list uses for the same
/// reason ([`list_error`]): `signature`, `malformed`, `too_large`, `expired`, `future` or `rollback`. The words are one set, so a
/// reader (`agora doctor`) never has to know which path refused the list.
pub fn rules_list_error(e: &crate::rules_update::ListError) -> InstallError {
    use crate::rules_update::ListError as E;
    let detail = match e {
        E::TooLarge => "too_large",
        E::BadSignature => "signature",
        E::Malformed => "malformed",
        E::Expired => "expired",
        E::Future { .. } => "future",
        E::Rollback { .. } => "rollback",
    };
    InstallError {
        code: Code::IndexInvalid,
        detail: detail.into(),
    }
}

/// Opens the rule list `payload` with its signature `sig` under the release key `key` at `now_ms`
/// ([`crate::rules_update::verify_rules_list`]) against this machine's own record (a record that cannot be read refuses every rule
/// list, #923). Writes nothing.
fn check_rules_list(
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<crate::rules_update::RulesList, InstallError> {
    let seen = read_list_state(agora_platform::open_read_no_follow(&rules_list_state_path(
        home,
    )))?;
    crate::rules_update::verify_rules_list(payload, sig, key, now_ms, seen)
        .map_err(|e| rules_list_error(&e))
}

/// Keeps a rule list the node was handed, as [`keep_first_party`] keeps the agent list: only when it opens ([`check_rules_list`]),
/// so one that is unsigned, signed by another key or under another namespace, expired, ahead of the clock, malformed or older than
/// the one kept is refused, and the kept one stays as it was.
pub fn keep_rules_list(
    home: &Path,
    payload: &str,
    sig: &str,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<crate::rules_update::RulesList, InstallError> {
    let list = check_rules_list(home, payload, sig, key, now_ms)?;
    keep_signed(
        home,
        &rules_list_path(home),
        MAX_RULES_LIST_FILE,
        RULES_LIST_STATE_NAME,
        payload,
        sig,
        list.version,
        || {},
    )?;
    Ok(list)
}

/// The kept rule list, checked again under `key` at `now_ms` as it was when kept (so one that expired since, or whose record moved
/// past it, is refused), and read only: nothing is written. `index_invalid` with `no_list` when none is kept. The node reads it when
/// it loads its manifests, and `agora doctor` to name why it is not used.
pub fn kept_rules_list(
    home: &Path,
    key: &agora_protocol::sshsig::PublicKey,
    now_ms: u64,
) -> Result<crate::rules_update::RulesList, InstallError> {
    let kept = read_signed(&rules_list_path(home), MAX_RULES_LIST_FILE)?;
    check_rules_list(home, &kept.payload, &kept.sshsig, key, now_ms)
}

/// Whether the machine keeps a list to offer from: the owner's own ([`source_path`]) or the first-party one ([`first_party_path`]),
/// a plain file either way (never one reached through a link).
pub fn has_list(home: &Path) -> bool {
    [source_path(home), first_party_path(home)]
        .iter()
        .any(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
}

/// The list the node offers from (ADR-0142 Amendment B): the owner's own list when the owner added one (their choice stays the
/// machine's source, whatever a release brings), else the first-party list checked under the release key `key` (`None`: the pinned
/// key file could not be read as a key, `index_invalid` with `release_key`; never another key in its place).
pub fn load_offered(
    home: &Path,
    key: Option<&agora_protocol::sshsig::PublicKey>,
    now_ms: u64,
) -> Result<AgentList, InstallError> {
    if std::fs::symlink_metadata(source_path(home)).is_ok() {
        return load_source(home, now_ms);
    }
    let two = std::fs::symlink_metadata(FirstParty::Two.path(home)).is_ok();
    if !two && std::fs::symlink_metadata(first_party_path(home)).is_err() {
        return err(Code::IndexInvalid, "no_list");
    }
    let Some(key) = key else {
        return err(Code::IndexInvalid, "release_key");
    };
    // ADR-0142 Amendment C: a node that holds the second list offers from it (it holds every entry of the first); one that cannot
    // open it now offers from the first, as before, so a damaged second list never takes the first away.
    if two {
        if let Ok(list) = load_first_party_of(FirstParty::Two, home, key, now_ms) {
            return Ok(list);
        }
    }
    load_first_party(home, key, now_ms)
}

// ---- the network seams ---------------------------------------------------------------------------------------------------

/// Names to addresses.
pub trait Resolver {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>>;
}

/// The system's resolver.
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        Ok((host, port).to_socket_addrs()?.map(|a| a.ip()).collect())
    }
}

/// One checked request: `addr` is the address the host resolved to and passed the address rules; a fetcher must connect there and
/// nowhere else, and must not follow a redirect.
#[derive(Debug, Clone)]
pub struct FetchRequest<'a> {
    pub url: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub addr: IpAddr,
    pub max_bytes: u64,
    pub timeout_secs: u64,
}

/// Writes the body of the response to `sink`. An `Err` from the sink ends the transfer.
pub trait Fetcher {
    fn fetch(&self, request: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError>;
}

/// Checks a detached signature over `signed`: `key_file` is the owner's file in `<AGORA_HOME>/agent-keys/`.
pub trait SignatureCheck {
    fn check(&self, key_file: &Path, signed: &Path, signature: &Path) -> Result<(), InstallError>;
}

/// Everything [`install`] reaches outside the disk.
pub struct Tools<'a> {
    pub resolver: &'a dyn Resolver,
    pub fetcher: &'a dyn Fetcher,
    pub signatures: &'a dyn SignatureCheck,
    /// The size cap of the download ([`MAX_DOWNLOAD_BYTES`] for the command line; tests lower it).
    pub max_download: u64,
    /// How long `verify` may run ([`VERIFY_TIMEOUT`] for the command line; tests lower it).
    pub verify_timeout: Duration,
    /// A failure to inject after the launcher moved (tests only; `None` for the command line).
    pub fault: Option<Fault>,
}

/// Where a test makes the install fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Right after the launcher moved, before `current` is written.
    BeforeCurrent,
    /// After `exe` is written, as if `current` could not be, and putting the records back fails too.
    RecordsUnrestorable,
    /// The process ends once the old launcher is set aside, before the new one is there: nothing is put back.
    DiedAside,
    /// The process ends once the new launcher is there, before the records are written: nothing is put back.
    DiedLinked,
}

/// What a record file (`exe`, `current`) held before the switch, so a failed switch can put it back exactly.
enum Was {
    Held(Vec<u8>),
    Absent,
    /// It could not be read (a folder in its place, say): it is left as it is.
    Unknown,
}

impl Was {
    fn of(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(b) => Was::Held(b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Was::Absent,
            Err(_) => Was::Unknown,
        }
    }

    /// Puts the file back as it was; `false` when that failed.
    fn put_back(&self, path: &Path) -> bool {
        match self {
            Was::Held(b) => agora_platform::write_private(path, b).is_ok(),
            Was::Absent => match std::fs::remove_file(path) {
                Ok(()) => true,
                Err(e) => e.kind() == io::ErrorKind::NotFound,
            },
            Was::Unknown => true,
        }
    }
}

impl<'a> Tools<'a> {
    /// The limits of the command line: [`MAX_DOWNLOAD_BYTES`] and [`VERIFY_TIMEOUT`].
    pub fn new(
        resolver: &'a dyn Resolver,
        fetcher: &'a dyn Fetcher,
        signatures: &'a dyn SignatureCheck,
    ) -> Self {
        Self {
            resolver,
            fetcher,
            signatures,
            max_download: MAX_DOWNLOAD_BYTES,
            verify_timeout: VERIFY_TIMEOUT,
            fault: None,
        }
    }
}

/// The tools the command line uses.
pub fn strict_tools() -> (SystemResolver, CurlFetcher, SshKeygen) {
    (SystemResolver, CurlFetcher, SshKeygen)
}

/// Whether the address is one a download must never go to: loopback, private, link-local, unique-local, CGNAT, unspecified,
/// multicast, documentation, benchmarking, reserved, and the IPv6 forms that carry an IPv4 address inside (mapped, NAT64, 6to4,
/// compatible) judged by the address inside.
pub fn blocked_address(ip: IpAddr) -> bool {
    fn v4(a: Ipv4Addr) -> bool {
        let o = a.octets();
        a.is_unspecified()
            || a.is_loopback()
            || a.is_private()
            || a.is_link_local()
            || a.is_broadcast()
            || a.is_multicast()
            || a.is_documentation()
            || o[0] == 0
            || (o[0] == 192 && o[1] == 88 && o[2] == 99)
            || (o[0] == 100 && (o[1] & 0xc0) == 64)
            || (o[0] == 192 && o[1] == 0 && o[2] == 0)
            || (o[0] == 198 && (o[1] & 0xfe) == 18)
            || o[0] >= 240
    }
    match ip {
        IpAddr::V4(a) => v4(a),
        IpAddr::V6(a) => {
            if let Some(m) = a.to_ipv4_mapped() {
                return v4(m);
            }
            let s = a.segments();
            a.is_unspecified()
                || a.is_loopback()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] == 0x2001 && (s[1] == 0x0db8 || s[1] == 0 || (s[1] == 2 && s[2] == 0)))
                || (s[0] == 0x100 && s[1..4].iter().all(|x| *x == 0))
                || (s[0] == 0x64
                    && s[1] == 0xff9b
                    && (s[2..6].iter().any(|x| *x != 0) || {
                        let [a, b] = [s[6].to_be_bytes(), s[7].to_be_bytes()];
                        v4(Ipv4Addr::new(a[0], a[1], b[0], b[1]))
                    }))
                || (s[0] == 0x2002 && {
                    let [a, b] = [s[1].to_be_bytes(), s[2].to_be_bytes()];
                    v4(Ipv4Addr::new(a[0], a[1], b[0], b[1]))
                })
                || s[..6].iter().all(|x| *x == 0)
        }
    }
}

/// Host and port of an `https://` address, checked again here (the list's syntax check is not trusted to be the only one).
fn split_url(url: &str) -> Result<(String, u16), InstallError> {
    let bad = || err(Code::DownloadFailed, "bad_url");
    let Some(rest) = url.strip_prefix("https://") else {
        return bad();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['@', '[', ']', ' ', '\\']) {
        return bad();
    }
    let (host, port) = match authority.split_once(':') {
        None => (authority, 443),
        Some((h, p)) => match p
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| p.parse::<u16>().ok())
            .flatten()
        {
            Some(p) if p != 0 => (h, p),
            _ => return bad(),
        },
    };
    let host = host.to_ascii_lowercase();
    // A name, never an address literal: the list refuses those too.
    if host.parse::<IpAddr>().is_ok() || host.is_empty() || !host.contains('.') {
        return err(Code::DownloadFailed, "ip_literal_or_bad_host");
    }
    Ok((host, port))
}

/// Counts and hashes what it writes, stops at `max`, and remembers why it stopped.
struct Sink<W: Write> {
    inner: W,
    hasher: Sha256,
    count: u64,
    max: u64,
    over: bool,
    failure: Option<io::Error>,
}

impl<W: Write> Write for Sink<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.count + buf.len() as u64 > self.max {
            self.over = true;
            return Err(io::Error::other("too large"));
        }
        match self.inner.write(buf) {
            Ok(n) => {
                self.hasher.update(&buf[..n]);
                self.count += n as u64;
                Ok(n)
            }
            Err(e) => {
                self.failure = Some(io::Error::new(e.kind(), "write"));
                Err(e)
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Downloads `url` into `out`: the host must resolve, every address it resolves to must pass [`blocked_address`], and the request
/// goes to the first of them. Returns the byte count and the SHA-256 (lower-case hex).
fn download(
    url: &str,
    tools: &Tools<'_>,
    max: u64,
    out: File,
) -> Result<(u64, String), InstallError> {
    let (host, port) = split_url(url)?;
    let addrs = tools
        .resolver
        .resolve(&host, port)
        .map_err(|_| InstallError {
            code: Code::DownloadFailed,
            detail: "resolve".into(),
        })?;
    if addrs.is_empty() {
        return err(Code::DownloadFailed, "resolve");
    }
    // One private answer among public ones refuses the whole name: a resolver that mixes them is how rebinding starts.
    if addrs.iter().any(|a| blocked_address(*a)) {
        return err(Code::DownloadFailed, "blocked_address");
    }
    let mut sink = Sink {
        inner: out,
        hasher: Sha256::new(),
        count: 0,
        max,
        over: false,
        failure: None,
    };
    let request = FetchRequest {
        url,
        host: &host,
        port,
        addr: addrs[0],
        max_bytes: max,
        timeout_secs: DOWNLOAD_SECS,
    };
    let result = tools.fetcher.fetch(&request, &mut sink);
    if sink.over {
        return err(Code::DownloadFailed, "too_large");
    }
    if let Some(e) = &sink.failure {
        return Err(io_err(e));
    }
    result?;
    sink.inner.sync_all().map_err(|e| io_err(&e))?;
    let sum = sink.hasher.finalize();
    Ok((sink.count, hex(sum.as_ref())))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- the strict tools ----------------------------------------------------------------------------------------------------

/// The arguments `curl` gets for a checked request. Ignores any `.curlrc` (`-q`, first), uses no proxy (a proxy would resolve the
/// name itself and defeat the pin), pins the checked address with `--resolve`, allows only https and no redirect at all (a 3xx is
/// a failure), and caps size and time. `%{stderr}%{http_code}` leaves the status where the body is not.
pub fn curl_args(r: &FetchRequest<'_>) -> Vec<String> {
    let addr = match r.addr {
        IpAddr::V4(a) => a.to_string(),
        IpAddr::V6(a) => format!("[{a}]"),
    };
    [
        "-q",
        "--globoff",
        "--silent",
        "--show-error",
        "--fail",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "0",
        "--noproxy",
        "*",
        "--tlsv1.2",
        "--connect-timeout",
        "20",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .chain([
        "--max-filesize".to_string(),
        r.max_bytes.to_string(),
        "--max-time".to_string(),
        r.timeout_secs.to_string(),
        "--resolve".to_string(),
        format!("{}:{}:{addr}", r.host, r.port),
        "--write-out".to_string(),
        "%{stderr}%{http_code}".to_string(),
        "--url".to_string(),
        r.url.to_string(),
    ])
    .collect()
}

/// Downloads with a `curl` subprocess (as `agora update` does), with the arguments of [`curl_args`].
pub struct CurlFetcher;

impl Fetcher for CurlFetcher {
    fn fetch(&self, r: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError> {
        let mut child = Command::new("curl")
            .args(curl_args(r))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    InstallError {
                        code: Code::ToolMissing,
                        detail: "curl".into(),
                    }
                } else {
                    InstallError {
                        code: Code::DownloadFailed,
                        detail: "spawn".into(),
                    }
                }
            })?;
        let mut stdout = child.stdout.take();
        let mut buf = vec![0u8; 64 * 1024];
        let mut stopped = false;
        while let Some(out) = stdout.as_mut() {
            match out.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if sink.write_all(&buf[..n]).is_err() {
                        stopped = true;
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    stopped = true;
                    break;
                }
            }
        }
        if stopped {
            let _ = child.kill();
            let _ = child.wait();
            // The sink knows why it refused; this error is only seen when it does not say.
            return err(Code::DownloadFailed, "stopped");
        }
        let mut diag = String::new();
        if let Some(e) = child.stderr.take() {
            let _ = e.take(8192).read_to_string(&mut diag);
        }
        let status = child.wait().map_err(|_| InstallError {
            code: Code::DownloadFailed,
            detail: "wait".into(),
        })?;
        match status.code() {
            Some(0) if diag.trim_end().ends_with("200") => Ok(()),
            Some(0) => err(Code::DownloadFailed, "http_status"),
            Some(28) => err(Code::Timeout, "download"),
            Some(63) => err(Code::DownloadFailed, "too_large"),
            _ => err(Code::DownloadFailed, "curl"),
        }
    }
}

/// Checks the detached signature with `ssh-keygen -Y verify` (as `agora update` does). `key_file` is in `allowed signers` format
/// and names the principal `agora-agent`.
pub struct SshKeygen;

impl SignatureCheck for SshKeygen {
    fn check(&self, key_file: &Path, signed: &Path, signature: &Path) -> Result<(), InstallError> {
        let input = File::open(signed).map_err(|e| io_err(&e))?;
        let status = Command::new("ssh-keygen")
            .args(["-Y", "verify", "-f"])
            .arg(key_file)
            .args(["-I", "agora-agent", "-n", "file", "-s"])
            .arg(signature)
            .stdin(input)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    InstallError {
                        code: Code::ToolMissing,
                        detail: "ssh-keygen".into(),
                    }
                } else {
                    InstallError {
                        code: Code::SignatureInvalid,
                        detail: "spawn".into(),
                    }
                }
            })?;
        if status.success() {
            Ok(())
        } else {
            err(Code::SignatureInvalid, "bad_signature")
        }
    }
}

// ---- finding what was installed -------------------------------------------------------------------------------------------

/// A program `agora agent install` put under `<AGORA_HOME>/agents/bin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The real file to start (the version folder's program on Unix, the launcher copy on Windows).
    pub path: PathBuf,
    /// The agent that owns the launcher and the version `current` names.
    pub name: String,
    pub version: String,
}

/// What the installer's own records say about a program name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// No agent folder owns this name (or it is not a plain file name).
    NotInstalled,
    /// Owned and every check passed.
    Installed(Installed),
    /// An agent folder owns it, but a check failed (a link, a folder or file others can write, a launcher that is not the
    /// installer's). It is not used.
    Unsafe,
}

/// The launcher file names the installer may have written for a manifest's `program`: the name itself and, on Windows, the name
/// with `.exe` (the installer writes `claude.exe` where the manifest launches `claude`). `windows` is a parameter so the mapping is
/// testable everywhere.
pub fn launcher_names(program: &str, windows: bool) -> Vec<String> {
    let mut names = vec![program.to_string()];
    if windows && Path::new(program).extension().is_none() {
        names.push(format!("{program}.exe"));
    }
    names
}

fn plain_name(program: &str) -> bool {
    let mut parts = Path::new(program).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(n)), None) if n == OsStr::new(program)
    ) && !program.is_empty()
}

/// ADR-0087 item 3: the program the installer made for `program`. See [`Lookup`]. Accepted only for a plain file name that an agent
/// folder's `exe` file owns, whose launcher in `<home>/agents/bin` is exactly what the installer writes (Unix: a link that resolves to
/// `agents/<name>/<current version>/<program>`; Windows: a regular file there), and where `agents`, `bin`, the version folder and the
/// file are real (not links), this user's, and not writable by group or others. Only reads the file system.
pub fn lookup_installed(home: &Path, program: &str) -> Lookup {
    if !plain_name(program) {
        return Lookup::NotInstalled;
    }
    let agents = agents_dir(home);
    let Some((exe, name)) = launcher_names(program, cfg!(windows))
        .into_iter()
        .find_map(|n| owner_of(&agents, &n).map(|o| (n, o)))
    else {
        return Lookup::NotInstalled;
    };
    match checked(home, &agents, &exe, name) {
        Some(i) => Lookup::Installed(i),
        None => Lookup::Unsafe,
    }
}

fn checked(home: &Path, agents: &Path, exe: &str, name: String) -> Option<Installed> {
    // A real folder of this user's that others cannot write to (`symlink_metadata`: a link is not a folder here).
    let safe_dir = |p: &Path| {
        std::fs::symlink_metadata(p)
            .is_ok_and(|m| m.is_dir() && !agora_platform::others_can_write(&m))
    };
    let bin = agents.join("bin");
    if !safe_dir(agents) || !safe_dir(&bin) {
        return None;
    }
    let canon_agents = std::fs::canonicalize(agents).ok()?;
    let version = installed_version(home, &name)?;
    let launcher = bin.join(exe);
    let linked = std::fs::symlink_metadata(&launcher)
        .or_else(|e| {
            // An update may be between its two renames ([`set_aside`]): one more look, only when a launcher of that name is set aside.
            if !launchers_aside(&bin).iter().any(|a| a.0 == launcher) {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(50));
            std::fs::symlink_metadata(&launcher)
        })
        .ok()?;
    let version_dir = agents.join(&name).join(&version);
    // ADR-0142 Amendment C: a tree's version folder names its entrypoint; the program is that file, never the launcher's copy.
    let tree = tree_entrypoint(&version_dir);
    let wanted = match (&tree, linked.is_symlink(), linked.is_file()) {
        (Some(rel), _, _) => {
            if !safe_dir(&version_dir) || !(linked.is_symlink() || linked.is_file()) {
                return None;
            }
            canon_agents.join(&name).join(&version).join(rel)
        }
        (None, true, _) => {
            if !safe_dir(&version_dir) {
                return None;
            }
            canon_agents.join(&name).join(&version).join(exe)
        }
        (None, false, true) => canon_agents.join("bin").join(exe),
        _ => return None,
    };
    // A tree's launcher on Unix resolves to its entrypoint; on Windows it is a copy, and the node starts the folder's own file.
    let path = match (&tree, linked.is_symlink()) {
        (Some(_), false) => std::fs::canonicalize(&wanted).ok()?,
        _ => std::fs::canonicalize(&launcher).ok()?,
    };
    if path != wanted {
        return None;
    }
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || agora_platform::others_can_write(&meta) {
        return None;
    }
    Some(Installed {
        path,
        name,
        version,
    })
}

/// ADR-0142 Amendment C: a tree version folder's entrypoint ([`ENTRYPOINT_RECORD`], a plain file of one relative path under the list's
/// rules), as a path below the folder; `None` for a folder of one program or a record that is not one.
fn tree_entrypoint(version_dir: &Path) -> Option<PathBuf> {
    let record = version_dir.join(ENTRYPOINT_RECORD);
    if !std::fs::symlink_metadata(&record).is_ok_and(|m| m.is_file() && m.len() <= 512) {
        return None;
    }
    let text = std::fs::read_to_string(&record).ok()?;
    let rel = crate::agent_packages::relative_path(text.trim_end_matches('\n'))?;
    Some(rel.split('/').collect())
}

/// [`lookup_installed`], keeping only an accepted program.
pub fn installed_program(home: &Path, program: &str) -> Option<Installed> {
    match lookup_installed(home, program) {
        Lookup::Installed(i) => Some(i),
        _ => None,
    }
}

// ---- names ---------------------------------------------------------------------------------------------------------------

/// The agent that owns the launcher `exe`, from the `exe` file each agent folder keeps (written when its launcher moved).
fn owner_of(agents: &Path, exe: &str) -> Option<String> {
    for e in std::fs::read_dir(agents).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with('.') || n == "bin" || !e.path().is_dir() {
            continue;
        }
        let owned = std::fs::read_to_string(e.path().join("exe")).unwrap_or_default();
        if owned.trim() == exe {
            return Some(n);
        }
    }
    None
}

/// `bin` is the launcher folder, not an agent; and a launcher name another agent already owns is never taken over.
fn check_names(home: &Path, name: &str, exe: &str) -> Result<(), InstallError> {
    if name == "bin" {
        return err(Code::Conflict, "reserved_name");
    }
    match owner_of(&agents_dir(home), exe) {
        Some(other) if other != name => err(Code::Conflict, "executable_owned"),
        _ => Ok(()),
    }
}

// ---- last seen list version ----------------------------------------------------------------------------------------------

/// The largest `list-state.json` that is read: it holds one number (`{"version":N}`); anything larger was not written by Agora.
pub const MAX_LIST_STATE_BYTES: u64 = 4096;

/// The detail of the refusal when `list-state.json` is there but cannot be read or understood (#923).
pub const LIST_STATE_UNREADABLE: &str = "list_state_unreadable";

/// `<AGORA_HOME>/agents/list-state.json`.
pub fn list_state_path(home: &Path) -> PathBuf {
    agents_dir(home).join(LIST_STATE_NAME)
}

/// The newest list version this machine accepted (`<AGORA_HOME>/agents/list-state.json`): 0 only when the file does not exist (no
/// list accepted yet). A file that is there but cannot be read or understood (no permission, a link or anything but a plain file,
/// larger than [`MAX_LIST_STATE_BYTES`], not `{"version":N}`) is `agent.install.index_invalid` with the detail
/// [`LIST_STATE_UNREADABLE`], never 0: an unknown version would let an older list through (#923). The file is opened without
/// following a link at its name and checked on the opened handle, so a link swapped in after any earlier look is refused, not read.
/// This look is a single read by path; [`remember_list_version`] reads the record again, and replaces it, through the one held
/// `agents` folder (#1000). It is only ever replaced by a rename, so a crash leaves the old one whole; the owner recovers from a
/// damaged one by removing it (docs/specs/agent-packages.md, rung 3).
pub fn last_seen_version(home: &Path) -> Result<u64, InstallError> {
    read_list_state(agora_platform::open_read_no_follow(&list_state_path(home)))
}

/// The record `name` in the held `agents` folder, read through that handle (see [`last_seen_version`]).
fn read_held_list_state(agents: &ConfinedDir, name: &str) -> Result<u64, InstallError> {
    read_list_state(agents.open_read(OsStr::new(name)))
}

const LIST_STATE_NAME: &str = "list-state.json";
/// ADR-0142 Amendment B: the first-party list's own record, kept and checked exactly as `list-state.json` is. Its versions are the
/// release key's, not the owner list's, so neither list's record can hold the other back.
const FIRST_PARTY_STATE_NAME: &str = "first-party-list-state.json";

/// The version in an opened `list-state.json` (`opened` is the open's result): see [`last_seen_version`].
fn read_list_state(opened: io::Result<File>) -> Result<u64, InstallError> {
    let unreadable = || InstallError {
        code: Code::IndexInvalid,
        detail: LIST_STATE_UNREADABLE.into(),
    };
    let file = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(_) => return Err(unreadable()),
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(unreadable());
    }
    // One byte past the cap is read, so a larger file is refused, never read into memory or cut.
    let mut bytes = Vec::new();
    file.take(MAX_LIST_STATE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    if bytes.len() as u64 > MAX_LIST_STATE_BYTES {
        return Err(unreadable());
    }
    // Only the documented object (a derived reader alone would also take a positional array, `[5]`, which no writer emits), then
    // the typed reader, which refuses a repeated `version` where a generic value keeps the last one (Codex's review of #997).
    let is_object =
        serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|v| v.is_object());
    if !is_object {
        return Err(unreadable());
    }
    serde_json::from_slice::<ListState>(&bytes)
        .map(|s| s.version)
        .map_err(|_| unreadable())
}

#[derive(serde::Deserialize)]
struct ListState {
    version: u64,
}

fn rolled_back(seen: u64, version: u64) -> Result<(), InstallError> {
    if version < seen {
        return err(Code::IndexInvalid, "rollback");
    }
    Ok(())
}

/// Records `version`, the list just opened, as the newest accepted, atomically, under the install lock (two processes cannot
/// interleave a read and a write). The record is read again here, so a list that was checked against an older record is refused
/// when a newer one was recorded meanwhile (`agent.install.index_invalid`, detail `rollback`); the same version is already recorded
/// and is accepted. A record that cannot be read is never replaced (#923). The lock, both reads and the replace go through the one
/// `agents` folder held open ([`ConfinedDir`]), never by path, so they all address the same folder even if another is put at its
/// path meanwhile (#1000).
pub fn remember_list_version(home: &Path, version: u64) -> Result<(), InstallError> {
    remember_list_version_with(home, LIST_STATE_NAME, version, &|| {})
}

/// [`remember_list_version`], with `opened` run once the `agents` folder is held, before anything in it is used (tests change the
/// folders there).
fn remember_list_version_with(
    home: &Path,
    name: &str,
    version: u64,
    opened: &dyn Fn(),
) -> Result<(), InstallError> {
    let (root, agents) = open_agents(home)?;
    opened();
    let seen = read_held_list_state(&root, name)?;
    rolled_back(seen, version)?;
    if version == seen {
        return Ok(());
    }
    let _lock = Lock::acquire(&root, &agents)?;
    let seen = read_held_list_state(&root, name)?;
    rolled_back(seen, version)?;
    if version == seen {
        return Ok(());
    }
    replace_held_list_state(&root, name, version).map_err(|e| io_err(&e))
}

/// Writes `{"version":N}` beside the record in the held folder (a new file, private from its creation: `0600` on Unix; on Windows it
/// takes the owner-only ACL the `agents` folder passes on) and renames it over the record, so a crash leaves the old one whole.
fn replace_held_list_state(agents: &ConfinedDir, name: &str, version: u64) -> io::Result<()> {
    let tmp = std::ffi::OsString::from(format!("{name}.tmp-{}", std::process::id()));
    // One left by a crashed run with this pid (the install lock is held, so no live run uses it).
    match agents.remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = agents.create_new(&tmp, 0o600)?;
    let result = file
        .write_all(format!("{{\"version\":{version}}}\n").as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| agents.rename_over(&file, &tmp, OsStr::new(name)));
    if result.is_err() {
        let _ = agents.remove_owned(&file, &tmp);
        return result;
    }
    // The rename itself survives a power loss only once the folder is on disk; failing that does not undo the write.
    let _ = agents.sync();
    Ok(())
}

/// Makes `<home>/agents` (private) and holds it open. The folder itself must not be a link or junction: it is refused, not followed
/// (what is below it is opened through the handle).
fn open_agents(home: &Path) -> Result<(ConfinedDir, PathBuf), InstallError> {
    let agents = agents_dir(home);
    if let Ok(m) = std::fs::symlink_metadata(&agents) {
        if m.file_type().is_symlink() || agora_platform::is_reparse_point(&m) || !m.is_dir() {
            return err(Code::IoFailed, "not_confined");
        }
    }
    std::fs::create_dir_all(&agents)
        .and_then(|()| agora_platform::restrict_to_owner(&agents))
        .map_err(|e| io_err(&e))?;
    let root = ConfinedDir::open_root(&agents).map_err(|e| io_err(&e))?;
    Ok((root, agents))
}

// ---- the install ---------------------------------------------------------------------------------------------------------

/// What an install did.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub version: String,
    pub previous: Option<String>,
    pub dir: PathBuf,
    pub launcher: PathBuf,
    /// The plan said the same version is installed: nothing was changed.
    pub unchanged: bool,
}

/// The install lock (audit F100): `<agents>/.lock`, held with the system's file lock (`File::try_lock`), which the system releases
/// when its owner ends, so a crash never leaves it held and nothing is taken over. While held it names its owner (`pid started boot`)
/// for versions before this one, which judge the lock by that text alone; a lock such a version holds (a live owner named in the file)
/// is respected. It is emptied on release and never removed: a file removed while another process has it open and is about to lock
/// it would let two processes hold locks on two different files. On Windows such a version cannot read a held lock (the system lock
/// is mandatory there) and judges it by its age, but the file is open without delete sharing, so it can neither rename nor remove it.
struct Lock {
    file: File,
}

/// How long [`Lock::acquire`] waits before an install is `in_progress`. A process started by another thread of this process holds a
/// copy of the lock's handle from its fork to its exec (the handle is close-on-exec), and the system counts that copy as holding the
/// lock: the wait outlasts such a copy, not another install.
const LOCK_WAIT: Duration = Duration::from_secs(1);

enum Holder {
    Alive,
    Gone,
    /// Empty or not understood.
    Unreadable,
}

fn own_text() -> String {
    let pid = std::process::id();
    match agora_platform::process_identity(pid) {
        Ok(i) => format!("{pid} {} {}", i.started, i.boot),
        Err(_) => pid.to_string(),
    }
}

fn holder(text: &str) -> Holder {
    let mut f = text.split_whitespace();
    let Some(pid) = f.next().and_then(|p| p.parse::<u32>().ok()) else {
        return Holder::Unreadable;
    };
    let started = f.next().and_then(|s| s.parse::<u64>().ok());
    let boot = f.next().unwrap_or("");
    match (started, agora_platform::process_identity(pid)) {
        // The same pid with another start time or boot is a different process: the owner is gone.
        (Some(s), Ok(now)) => {
            if now.started == s && now.boot == boot {
                Holder::Alive
            } else {
                Holder::Gone
            }
        }
        (Some(_), Err(e)) if e.kind() == io::ErrorKind::NotFound => Holder::Gone,
        _ => {
            if agora_platform::process_exists(pid) {
                Holder::Alive
            } else {
                Holder::Gone
            }
        }
    }
}

impl Lock {
    /// Takes the lock in the held `agents` folder (`root`, whose path is `agents`; the lock file is opened through the handle, #1000).
    fn acquire(root: &ConfinedDir, agents: &Path) -> Result<Self, InstallError> {
        let mut file =
            open_lock(agents, &|| root.open_lock(OsStr::new(".lock"))).map_err(|e| io_err(&e))?;
        let end = Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(std::fs::TryLockError::WouldBlock) => return err(Code::InProgress, "locked"),
                Err(std::fs::TryLockError::Error(e)) => return Err(io_err(&e)),
            }
        }
        // What is left in the file is a crashed owner's (gone) or the lock of a version without the system lock (alive).
        let mut seen = Vec::new();
        file.read_to_end(&mut seen).map_err(|e| io_err(&e))?;
        if matches!(holder(&String::from_utf8_lossy(&seen)), Holder::Alive) {
            return err(Code::InProgress, "locked");
        }
        file.set_len(0)
            .and_then(|()| file.seek(io::SeekFrom::Start(0)))
            .and_then(|_| file.write_all(own_text().as_bytes()))
            .map_err(|e| io_err(&e))?;
        Ok(Self { file })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Emptied while still held; the system lock goes with the handle.
        let _ = self.file.set_len(0);
    }
}

/// Opens `<agents>/.lock` with `open` (the private open, through the held folder). An older version that ended between putting a lock back (`hard_link`) and
/// removing the name it had moved it to left `.lock` with a second name, which the open refuses (`InvalidInput`). That name is only
/// ever a `.lock.stale-*` one: those go and the open is tried once more (review of audit F100), also when this caller removed
/// nothing, since another caller may have removed the name first (Codex's re-review of #934). A second name of any other kind is
/// still refused. Opening is not holding: the system lock taken afterwards still admits one holder.
fn open_lock(agents: &Path, open: &dyn Fn() -> io::Result<File>) -> io::Result<File> {
    match open() {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            remove_stale_lock_names(agents);
            open()
        }
        r => r,
    }
}

/// Removes the `.lock.stale-*` names older versions left in the agents folder.
fn remove_stale_lock_names(agents: &Path) {
    for e in std::fs::read_dir(agents).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".lock.stale-")
            && std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_file())
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Removes what a crashed install left: `.tmp-*` and `.lock.stale-*` in the agents folder and half-made launchers in `bin`.
fn clean_leftovers(agents: &Path) {
    let remove = |path: &Path| {
        match std::fs::symlink_metadata(path) {
            Ok(m) if m.is_dir() => {
                let _ = std::fs::remove_dir_all(path);
            }
            Ok(_) => {
                let _ = std::fs::remove_file(path);
            }
            Err(_) => {}
        };
    };
    for e in std::fs::read_dir(agents).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with(".tmp-") || n.starts_with(".lock.stale-") {
            remove(&e.path());
        }
    }
    for e in std::fs::read_dir(agents.join("bin"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if e.file_name().to_string_lossy().contains(".tmp-") {
            remove(&e.path());
        }
    }
}

struct TempDir {
    path: PathBuf,
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The file name a launcher that is a copy is set aside under while a new one takes its place: `<launcher>.before-<n>`.
const ASIDE: &str = ".before-";

/// The launchers of `bin` set aside by a switch, as (launcher, number, path).
fn launchers_aside(bin: &Path) -> Vec<(PathBuf, u64, PathBuf)> {
    let mut found: Vec<_> = std::fs::read_dir(bin)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (launcher, n) = name.rsplit_once(ASIDE)?;
            Some((bin.join(launcher), n.parse().ok()?, e.path()))
        })
        .collect();
    found.sort();
    found
}

/// Sets a launcher that is a copy (Windows) aside by a rename in its own folder, which works while the program runs; its new path.
/// `None` for a link, whose target says all there is to put back, and where there is no launcher.
fn set_aside(bin: &Path, launcher: &Path) -> io::Result<Option<PathBuf>> {
    if !is_plain_file(launcher) {
        return Ok(None);
    }
    // One left behind may still be running and so cannot be replaced: always a number above the ones there.
    let n = launchers_aside(bin).iter().map(|a| a.1).max().unwrap_or(0) + 1;
    let mut aside = launcher.as_os_str().to_owned();
    aside.push(format!("{ASIDE}{n}"));
    let aside = PathBuf::from(aside);
    std::fs::rename(launcher, &aside)?;
    Ok(Some(aside))
}

/// Finishes or undoes a switch whose process ended half-way, for every launcher set aside: one that is missing comes back, and so does
/// one whose place was taken by a copy that is not the version its agent's record names. Where the switch was done, or for all but the
/// newest, the one set aside goes. Where nothing can be told, both stay. The install lock is held.
/// Nothing removes an installed agent today; what does one day must clear its launchers set aside too, or this brings one back.
fn mend_launchers_locked(agents: &Path) {
    let mut aside = launchers_aside(&agents.join("bin"));
    while let Some((launcher, _, newest)) = aside.pop() {
        let done = if std::fs::symlink_metadata(&launcher).is_ok() {
            launcher_is_current(agents, &launcher)
        } else {
            Some(false)
        };
        let settled = match done {
            Some(false) => std::fs::rename(&newest, &launcher).is_ok(),
            Some(true) => {
                let _ = std::fs::remove_file(&newest);
                true
            }
            None => false,
        };
        aside.retain(|(l, _, older)| {
            let same = *l == launcher;
            if same && settled {
                let _ = std::fs::remove_file(older);
            }
            !same
        });
    }
}

/// Whether `launcher` is the version its agent's `current` names; `None` when the records or the version folder cannot say.
fn launcher_is_current(agents: &Path, launcher: &Path) -> Option<bool> {
    let name = owner_of(agents, launcher.file_name()?.to_str()?)?;
    let version = current_of(agents, &name)?;
    let program = launcher_program(agents, launcher, &name, &version)?;
    is_plain_file(&program).then(|| launcher_uses(launcher, &name, &version))
}

/// Puts right what an install whose process ended half-way left of its launchers ([`mend_launchers_locked`]). For a node's start; does
/// nothing, and takes no lock, when no launcher is set aside, and leaves it to a running install when one holds the lock.
pub fn mend_launchers(home: &Path) {
    if launchers_aside(&agents_dir(home).join("bin")).is_empty() {
        return;
    }
    if let Ok((root, agents)) = open_agents(home) {
        if let Ok(_lock) = Lock::acquire(&root, &agents) {
            mend_launchers_locked(&agents);
        }
    }
}

fn is_plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Whether two plain files hold the same bytes: their sizes first, then the bytes.
fn same_bytes(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| {
        std::fs::symlink_metadata(p)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|m| m.len())
    };
    if size(a).is_none() || size(a) != size(b) {
        return false;
    }
    let (Ok(a), Ok(b)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let (mut a, mut b) = (io::BufReader::new(a), io::BufReader::new(b));
    loop {
        let (Ok(x), Ok(y)) = (io::BufRead::fill_buf(&mut a), io::BufRead::fill_buf(&mut b)) else {
            return false;
        };
        let n = x.len().min(y.len());
        if x[..n] != y[..n] {
            return false;
        }
        if n == 0 {
            return x.len() == y.len();
        }
        io::BufRead::consume(&mut a, n);
        io::BufRead::consume(&mut b, n);
    }
}

/// The version `<name>/current` names.
fn current_of(agents: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(agents.join(name).join("current")).ok()?;
    let v = text.trim();
    valid_component_text(v).then(|| v.to_string())
}

/// The program in the folder `<name>/<version>` that `launcher` stands for.
fn launcher_program(agents: &Path, launcher: &Path, name: &str, version: &str) -> Option<PathBuf> {
    let dir = agents.join(name).join(version);
    let program = tree_entrypoint(&dir).or_else(|| launcher.file_name().map(PathBuf::from))?;
    Some(dir.join(program))
}

/// [`launcher_uses`] for a launcher that is a copy: the version `current` names when the copy is that one, else any version whose
/// program has the copy's bytes.
fn copy_uses(launcher: &Path, name: &str, version: &str) -> bool {
    let Some(agents) = launcher.parent().and_then(Path::parent) else {
        return false;
    };
    let is = |v: &str| {
        launcher_program(agents, launcher, name, v).is_some_and(|p| same_bytes(launcher, &p))
    };
    match current_of(agents, name) {
        Some(current) if is(&current) => current == version,
        _ => is(version),
    }
}

/// Whether nothing says what a launcher that is a copy stands for: neither record of its agent can be read and no version folder holds
/// its program.
fn launcher_unknown(agents: &Path, launcher: &Path, name: &str) -> bool {
    is_plain_file(launcher)
        && current_of(agents, name).is_none()
        && std::fs::read_to_string(agents.join(name).join("exe")).is_err()
        && !std::fs::read_dir(agents.join(name))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .any(|v| valid_component_text(&v) && copy_uses(launcher, name, &v))
}

/// Whether the launcher in `bin` leads to the folder `<name>/<version>`: its link names it (Unix), or it is a copy of that folder's
/// program (Windows, [`copy_uses`]).
fn launcher_uses(launcher: &Path, name: &str, version: &str) -> bool {
    let Ok(target) = std::fs::read_link(launcher) else {
        return copy_uses(launcher, name, version);
    };
    // `../<name>/<version>/<program>`, the program a file at the top or (ADR-0142 Amendment C) a tree's entrypoint below it.
    // The launcher is always written relative; a program at the top is also read from its end, as before.
    let mut parts = target.components().map(|c| c.as_os_str().to_owned());
    let forward = parts.next().as_deref() == Some(OsStr::new(".."))
        && parts.next().as_deref() == Some(OsStr::new(name))
        && parts.next().as_deref() == Some(OsStr::new(version));
    let mut back = target.components().rev().skip(1);
    let v = back.next().map(|c| c.as_os_str().to_owned());
    let n = back.next().map(|c| c.as_os_str().to_owned());
    forward || (v.as_deref() == Some(OsStr::new(version)) && n.as_deref() == Some(OsStr::new(name)))
}

/// After a failed switch, removes a launcher under a name the previous version did not have: the one this attempt `created` (a link,
/// or a copy where links are not made), or one that leads to the new version.
fn remove_new_launcher(launcher: &Path, name: &str, version: &str, created: bool) {
    if created || launcher_uses(launcher, name, version) {
        let _ = std::fs::remove_file(launcher);
    }
}

/// Removes a version folder unless the launcher resolves into it.
fn remove_version(launcher: &Path, name: &str, version: &str, path: &Path) {
    if !launcher_uses(launcher, name, version) {
        let _ = std::fs::remove_dir_all(path);
    }
}

/// Installs the planned program. `home` is `<AGORA_HOME>`.
///
/// In order: lock (one install per machine), remove leftovers of a crash, download into a temporary folder (address rules,
/// size cap, SHA-256 equal to the entry's), the detached signature when the entry names a key (the key file must be in
/// `<home>/agent-keys/<key>.pub`), move the folder to `<name>/<version>`, run `verify` (10 seconds, scrubbed environment) and
/// check the program exists, then move the launcher in `bin`, write `current` and the `exe` owner file, then drop all but the new
/// and the previous version. A failure before the launcher moves removes the new folder and leaves the launcher untouched. A
/// failure after it puts the previous launcher back (or removes the new one when there was none) before the new folder is
/// removed; a folder the launcher resolves into is never removed.
pub fn install(
    plan: &Plan,
    _approval: &Approval,
    home: &Path,
    tools: &Tools<'_>,
) -> Result<Outcome, InstallError> {
    if !valid_name(&plan.name) || !valid_component_text(&plan.version) {
        return err(Code::IoFailed, "bad_name");
    }
    let (root, agents) = open_agents(home)?;
    let _lock = Lock::acquire(&root, &agents)?;
    install_locked(plan, home, tools, &root, &agents)
}

/// ADR-0166: the machine's install lock held by something other than an install (an agent's own updater), so an install and a
/// self-update never run at once, in this process or another. Let go when dropped.
pub struct InstallLock {
    _lock: Lock,
}

/// Takes the machine's install lock ([`Lock`], `<agents>/.lock`) for as long as the returned value lives; `in_progress` when an
/// install or another self-update holds it.
pub fn hold_install_lock(home: &Path) -> Result<InstallLock, InstallError> {
    let (root, agents) = open_agents(home)?;
    Ok(InstallLock {
        _lock: Lock::acquire(&root, &agents)?,
    })
}

/// ADR-0142 item 4: an install approved by a person's signed word on a plan the node showed earlier. The machine's install lock is
/// taken first; only then does `replan` plan again from the node's own list and check it against what was signed
/// ([`Approval::signed`]), so the list, the installed version or another install cannot change between that check and the install.
/// `replan` gives the plan to install and its approval, or the refusal (`approval_mismatch`, `downgrade`, ...) with nothing done.
pub fn install_replanned(
    home: &Path,
    tools: &Tools<'_>,
    replan: impl FnOnce() -> Result<(Plan, Approval), InstallError>,
) -> Result<Outcome, InstallError> {
    let (root, agents) = open_agents(home)?;
    let _lock = Lock::acquire(&root, &agents)?;
    let (plan, _approval) = replan()?;
    if !valid_name(&plan.name) || !valid_component_text(&plan.version) {
        return err(Code::IoFailed, "bad_name");
    }
    install_locked(&plan, home, tools, &root, &agents)
}

/// [`install`] once the machine's install lock is held.
fn install_locked(
    plan: &Plan,
    home: &Path,
    tools: &Tools<'_>,
    root: &ConfinedDir,
    agents: &Path,
) -> Result<Outcome, InstallError> {
    let key_file = match &plan.signature {
        None => None,
        Some((_, key)) => {
            let f = home.join("agent-keys").join(format!("{key}.pub"));
            if !std::fs::metadata(&f).is_ok_and(|m| m.is_file()) {
                return err(Code::SignatureInvalid, "key_missing");
            }
            Some(f)
        }
    };
    // What the plan saw may have changed while waiting for the lock.
    let installed = installed_version(home, &plan.name);
    if installed.as_deref() == Some(plan.version.as_str()) {
        return Ok(Outcome {
            version: plan.version.clone(),
            previous: installed,
            dir: plan.target_dir.clone(),
            launcher: agents.join("bin").join(&plan.exe),
            unchanged: true,
        });
    }
    check_names(home, &plan.name, &plan.exe)?;
    clean_leftovers(agents);
    mend_launchers_locked(agents);

    // A kept version (ADR-0142 Amendment A) is already in its folder: no download, nothing staged.
    let staged = if plan.kept {
        None
    } else {
        Some(stage_download(
            plan,
            tools,
            root,
            agents,
            key_file.as_deref(),
        )?)
    };

    // Put the folder where it will live (not yet linked).
    let name_dir = root
        .subdir(OsStr::new(&plan.name), true)
        .map_err(|e| io_err(&e))?;
    let name_path = agents.join(&plan.name);
    agora_platform::restrict_to_owner(&name_path).map_err(|e| io_err(&e))?;
    let version_path = name_path.join(&plan.version);
    let bin = agents.join("bin");
    let launcher = bin.join(&plan.exe);
    if let Some((_, stage)) = &staged {
        match name_dir
            .entry(OsStr::new(&plan.version))
            .map_err(|e| io_err(&e))?
        {
            None => {}
            // A folder of that version that nothing uses (an earlier failure, a version that was rolled back) is replaced; one the
            // launcher resolves into is live and is left alone.
            Some(e) if e.kind == EntryKind::Folder => {
                if launcher_uses(&launcher, &plan.name, &plan.version)
                    || launcher_unknown(agents, &launcher, &plan.name)
                {
                    return err(Code::IoFailed, "in_use");
                }
                std::fs::remove_dir_all(&version_path).map_err(|e| io_err(&e))?;
            }
            Some(_) => name_dir
                .remove_file(OsStr::new(&plan.version))
                .map_err(|e| io_err(&e))?,
        }
        std::fs::rename(stage, &version_path).map_err(|e| io_err(&e))?;
    }

    // Verify before anything live changes. Its HOME and working folder are a new folder in this attempt's temporary folder, never
    // the version folder, so what the program writes for itself (Codex's `.codex`) is not left beside the files that were checked: it
    // is removed as soon as the verify ends, and with the temporary folder (or by `clean_leftovers` after a crash) at the latest.
    let tmp_name = format!(".tmp-{}", std::process::id());
    let _kept_tmp = staged.is_none().then(|| TempDir {
        path: agents.join(&tmp_name),
    });
    let verify_home = agents.join(&tmp_name).join(VERIFY_HOME);
    let checked = (|| {
        let program = version_path.join(plan.program_rel());
        if !std::fs::symlink_metadata(&program).is_ok_and(|m| m.is_file()) {
            return err(Code::VerifyFailed, "program_missing");
        }
        root.subdir(OsStr::new(&tmp_name), true)
            .and_then(|t| t.subdir(OsStr::new(VERIFY_HOME), true))
            .map_err(|e| io_err(&e))?;
        agora_platform::restrict_to_owner(&verify_home).map_err(|e| io_err(&e))?;
        // ADR-0142 Amendment C: a tree's entrypoint runs by its full path in the new folder, beside the files it looks for.
        let ran = run_verify(&program, &plan.verify, &verify_home, tools.verify_timeout);
        let _ = std::fs::remove_dir_all(&verify_home);
        ran
    })();
    // A kept program is read again after it ran: what is linked is what the person signed, or nothing changes.
    let checked = checked.and_then(|()| {
        if plan.kept
            && kept_program_sha256(home, &plan.name, &plan.version, &plan.exe)
                .ok()
                .as_deref()
                != Some(plan.sha256.as_str())
        {
            return err(Code::ApprovalMismatch, "kept_changed");
        }
        Ok(())
    });
    if let Err(e) = checked {
        // The launcher was not touched and still resolves to what it did. A kept folder stays as it was.
        if !plan.kept {
            remove_version(&launcher, &plan.name, &plan.version, &version_path);
        }
        return Err(e);
    }

    let old_target = std::fs::read_link(&launcher).ok();
    // Whether this attempt makes the launcher where there was none (a link, or a copy on Windows, which `launcher_uses` cannot read).
    let launcher_was_there = std::fs::symlink_metadata(&launcher).is_ok();
    let mut created = false;
    let mut aside = None;
    // The records as they were, put back exactly if the switch fails (Codex review of #1027: the `exe` record too, so a renamed
    // program's new name is not left owned by a version that was rolled back).
    let (exe_was, current_was) = (
        Was::of(&name_path.join("exe")),
        Was::of(&name_path.join("current")),
    );
    let same_exe =
        matches!(&exe_was, Was::Held(b) if String::from_utf8_lossy(b).trim() == plan.exe);
    // Switch, then record. Any failure puts the launcher back before the new folder goes.
    let switched = (|| -> Result<(), InstallError> {
        root.subdir(OsStr::new("bin"), true)
            .map_err(|e| io_err(&e))?;
        agora_platform::restrict_to_owner(&bin).map_err(|e| io_err(&e))?;
        // The new launcher is made whole and checked under another name first, so that only two renames lie between the old and it.
        let ready = bin.join(format!("{}.tmp-{}", plan.exe, std::process::id()));
        link(plan, &plan.version, &version_path, &ready)?;
        if is_plain_file(&ready) && !same_bytes(&ready, &version_path.join(plan.program_rel())) {
            return err(Code::ChecksumMismatch, "copy");
        }
        aside = set_aside(&bin, &launcher).map_err(|e| io_err(&e))?;
        if tools.fault == Some(Fault::DiedAside) {
            return err(Code::IoFailed, "injected");
        }
        std::fs::rename(&ready, &launcher).map_err(|e| io_err(&e))?;
        created = !launcher_was_there;
        if tools.fault == Some(Fault::DiedLinked) {
            return err(Code::IoFailed, "injected");
        }
        if tools.fault == Some(Fault::BeforeCurrent) {
            return err(Code::IoFailed, "injected");
        }
        agora_platform::write_private(&name_path.join("exe"), plan.exe.as_bytes())
            .map_err(|e| io_err(&e))?;
        if tools.fault == Some(Fault::RecordsUnrestorable) {
            return err(Code::IoFailed, "injected");
        }
        agora_platform::write_private(&name_path.join("current"), plan.version.as_bytes())
            .map_err(|e| io_err(&e))
    })();
    if matches!(tools.fault, Some(Fault::DiedAside | Fault::DiedLinked)) {
        return err(Code::IoFailed, "injected");
    }
    if let Err(e) = switched {
        let _ = std::fs::remove_file(bin.join(format!("{}.tmp-{}", plan.exe, std::process::id())));
        let mut launcher_back = true;
        match (&old_target, installed.as_deref()) {
            // The very copy that was there, whatever the records say.
            _ if aside.is_some() => {
                launcher_back = aside.is_some_and(|a| std::fs::rename(a, &launcher).is_ok());
            }
            // Exactly what the launcher pointed at before, even when `current` could not be read.
            (Some(t), _) => {
                let _ = agora_platform::install_launcher(&bin.join(t), t, &launcher);
            }
            // The previous version had this launcher name (its launcher went missing): it points there again.
            (None, Some(old)) if same_exe => {
                let _ = link(plan, old, &name_path.join(old), &launcher);
            }
            // A new launcher name (a first install, or an update that renamed the program): it goes; the old one was not touched.
            (None, _) => remove_new_launcher(&launcher, &plan.name, &plan.version, created),
        }
        let restored = exe_was.put_back(&name_path.join("exe"))
            & current_was.put_back(&name_path.join("current"))
            & launcher_back
            & (tools.fault != Some(Fault::RecordsUnrestorable));
        if !plan.kept {
            remove_version(&launcher, &plan.name, &plan.version, &version_path);
        }
        if !restored {
            // Not a clean rollback: said as such, not as the write failure that started it.
            return err(Code::IoFailed, "rollback_incomplete");
        }
        return Err(e);
    }
    // A copy that still runs cannot be removed on Windows: the next install or start does it.
    if let Some(a) = aside {
        let _ = std::fs::remove_file(a);
    }
    prune(
        &name_path,
        &launcher,
        &plan.name,
        &plan.version,
        installed.as_deref(),
    );
    Ok(Outcome {
        version: plan.version.clone(),
        previous: installed,
        dir: version_path,
        launcher,
        unchanged: false,
    })
}

/// Downloads and checks the planned program into a staging folder of its own (the hash, then the detached signature, then the one
/// program out of an archive), ready to be moved to `<name>/<version>`. The folder goes when the returned guard is dropped.
fn stage_download(
    plan: &Plan,
    tools: &Tools<'_>,
    root: &ConfinedDir,
    agents: &Path,
    key_file: Option<&Path>,
) -> Result<(TempDir, PathBuf), InstallError> {
    let tmp_name = format!(".tmp-{}", std::process::id());
    let tmp = TempDir {
        path: agents.join(&tmp_name),
    };
    let tmp_dir = root
        .subdir(OsStr::new(&tmp_name), true)
        .map_err(|e| io_err(&e))?;
    let stage_dir = tmp_dir
        .subdir(OsStr::new("stage"), true)
        .map_err(|e| io_err(&e))?;
    let stage = tmp.path.join("stage");
    agora_platform::restrict_to_owner(&tmp.path).map_err(|e| io_err(&e))?;
    agora_platform::restrict_to_owner(&stage).map_err(|e| io_err(&e))?;

    // Download and check: the program itself, or the archive holding it (beside the stage, never in it). F2451: the program's bytes
    // are written here to a file that is never run (`<exe>.part`); the program itself is made from it by a child process below, so
    // no thread of this process ever holds the program open for writing and a fork elsewhere cannot make it "busy" when it is run.
    const ARCHIVE: &str = "download.tar.gz";
    let part = format!("{}.part", plan.exe);
    let packed = plan.archive.is_some() || plan.tree.is_some();
    let fetched = if packed {
        tmp_dir.create_new(OsStr::new(ARCHIVE), 0o600)
    } else {
        tmp_dir.create_new(OsStr::new(&part), 0o600)
    }
    .map_err(|e| io_err(&e))?;
    let (count, sum) = download(&plan.url, tools, tools.max_download, fetched)?;
    if count == 0 || sum != plan.sha256 {
        return err(Code::ChecksumMismatch, "sha256");
    }
    let signed_file = if packed {
        tmp.path.join(ARCHIVE)
    } else {
        tmp.path.join(&part)
    };
    if let (Some((sig_url, _)), Some(key_file)) = (&plan.signature, &key_file) {
        let sig = tmp_dir
            .create_new(OsStr::new("download.sig"), 0o600)
            .map_err(|e| io_err(&e))?;
        download(
            sig_url,
            tools,
            MAX_SIGNATURE_BYTES.min(tools.max_download),
            sig,
        )?;
        tools
            .signatures
            .check(key_file, &signed_file, &tmp.path.join("download.sig"))?;
    }
    // ADR-0142 Amendment C: only after the hash and the signature, a tree's files, whole or none.
    if let Some(tree) = &plan.tree {
        stage_tree(
            plan,
            tree,
            (&tmp_dir, &tmp.path),
            (&stage_dir, &stage),
            ARCHIVE,
            count,
        )?;
        return Ok((tmp, stage));
    }
    // Only after the hash and the signature: the one program the entry names, out of the archive, by the bounded reader.
    if let Some(cmd) = &plan.archive {
        let archive = tmp_dir
            .open_read(OsStr::new(ARCHIVE))
            .map_err(|e| io_err(&e))?;
        let mut program = tmp_dir
            .create_new(OsStr::new(&part), 0o600)
            .map_err(|e| io_err(&e))?;
        crate::archive::extract_program(
            io::BufReader::new(archive),
            cmd,
            &mut program,
            crate::archive::MAX_INFLATED_BYTES,
        )
        .map_err(|e| match e {
            crate::archive::ArchiveError::Write(kind) => io_err(&io::Error::from(kind)),
            other => InstallError {
                code: Code::UnsupportedFormat,
                detail: other.word().into(),
            },
        })?;
        program.sync_all().map_err(|e| io_err(&e))?;
    }
    // F2451: the program is a new file made by a child process, and must hold exactly the bytes that were checked.
    let written = sha256_of(
        tmp_dir
            .open_read(OsStr::new(&part))
            .map_err(|e| io_err(&e))?,
    )?;
    agora_platform::copy_to_new_file_in_child(&tmp.path.join(&part), &stage.join(&plan.exe))
        .map_err(|e| io_err(&e))?;
    let _ = std::fs::remove_file(tmp.path.join(&part));
    agora_platform::set_executable(&stage.join(&plan.exe), true).map_err(|e| io_err(&e))?;
    // ADR-0142 Amendment A: who published this program and its bytes, so a later go-back to this folder can tell it is still the same.
    let program = stage_dir
        .open_read(OsStr::new(&plan.exe))
        .map_err(|e| io_err(&e))?;
    let program_sha256 = sha256_of(program)?;
    if program_sha256 != written {
        return err(Code::ChecksumMismatch, "copy");
    }
    let record = format!(
        "{ORIGIN_HEAD}\n{}\n{}\n{}\n",
        plan.publisher, plan.publisher_key, program_sha256
    );
    let mut origin = stage_dir
        .create_new(OsStr::new(ORIGIN), 0o600)
        .map_err(|e| io_err(&e))?;
    origin
        .write_all(record.as_bytes())
        .and_then(|()| origin.sync_all())
        .map_err(|e| io_err(&e))?;
    Ok((tmp, stage))
}

/// ADR-0142 Amendment C: a tree's files out of the checked archive `archive` (in `tmp`) into `stage`, all or none (the caller drops the
/// temporary folder on any refusal). The disk must hold four times the download first. Folders are made through the held handles,
/// never through a link, and kept to their owner; each file is new (`create_new`). A program is written aside and made in place by a
/// child process (F2451, as one program is), its bytes checked again; the written modes come from the list's `exec` alone. Then the
/// records: who published it and the entrypoint's bytes ([`ORIGIN`]), and the entrypoint ([`ENTRYPOINT_RECORD`]).
fn stage_tree(
    plan: &Plan,
    tree: &TreePlan,
    (tmp_dir, tmp): (&ConfinedDir, &Path),
    (stage_dir, stage): (&ConfinedDir, &Path),
    archive: &str,
    downloaded: u64,
) -> Result<(), InstallError> {
    let room = agora_platform::free_space(tmp).map_err(|e| io_err(&e))?;
    if room < downloaded.saturating_mul(4) {
        return err(Code::DiskFull, "room");
    }
    let reader = tmp_dir
        .open_read(OsStr::new(archive))
        .map_err(|e| io_err(&e))?;
    let files: Vec<(&str, bool)> = tree
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.exec))
        .collect();
    let mut sink = TreeStage {
        stage_dir,
        tmp_dir,
        programs: Vec::new(),
    };
    crate::archive::extract_tree(
        io::BufReader::new(reader),
        &tree.root,
        &files,
        &mut sink,
        crate::archive::MAX_INFLATED_BYTES,
    )
    .map_err(|e| archive_error(&e))?;
    for (part, rel) in std::mem::take(&mut sink.programs) {
        let want = sha256_of(
            tmp_dir
                .open_read(OsStr::new(&part))
                .map_err(|e| io_err(&e))?,
        )?;
        let dst: PathBuf = stage.join(rel.split('/').collect::<PathBuf>());
        agora_platform::copy_to_new_file_in_child(&tmp.join(&part), &dst)
            .map_err(|e| io_err(&e))?;
        let _ = tmp_dir.remove_file(OsStr::new(&part));
        agora_platform::set_executable(&dst, true).map_err(|e| io_err(&e))?;
        if sha256_of(open_in(stage_dir, &rel).map_err(|e| io_err(&e))?)? != want {
            return err(Code::ChecksumMismatch, "copy");
        }
    }
    let entry_sha = sha256_of(open_in(stage_dir, &tree.entrypoint).map_err(|e| io_err(&e))?)?;
    for (name, text) in [
        (
            ORIGIN,
            format!(
                "{ORIGIN_HEAD}\n{}\n{}\n{entry_sha}\n",
                plan.publisher, plan.publisher_key
            ),
        ),
        (ENTRYPOINT_RECORD, format!("{}\n", tree.entrypoint)),
    ] {
        let mut f = stage_dir
            .create_new(OsStr::new(name), 0o600)
            .map_err(|e| io_err(&e))?;
        f.write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|e| io_err(&e))?;
    }
    Ok(())
}

/// An archive's refusal as the install's: a write's own error, or the reader's stable word under `unsupported_format`.
fn archive_error(e: &crate::archive::ArchiveError) -> InstallError {
    match e {
        crate::archive::ArchiveError::Write(kind) => io_err(&io::Error::from(*kind)),
        other => InstallError {
            code: Code::UnsupportedFormat,
            detail: other.word().into(),
        },
    }
}

/// The regular file at `rel` (`/`-separated) below `dir`, through the held handles: no part may be a link.
fn open_in(dir: &ConfinedDir, rel: &str) -> io::Result<std::fs::File> {
    let parts: Vec<&str> = rel.split('/').collect();
    let Some((last, folders)) = parts.split_last() else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    let mut held: Option<ConfinedDir> = None;
    for f in folders {
        let next = held.as_ref().unwrap_or(dir).subdir(OsStr::new(f), false)?;
        held = Some(next);
    }
    held.as_ref().unwrap_or(dir).open_read(OsStr::new(last))
}

/// ADR-0142 Amendment C: where [`crate::archive::extract_tree`] writes a staged tree: folders made below the stage through its
/// handle (never through a link; each kept to its owner), a plain file made new in place, a program made new beside the stage as
/// `.prog-<n>` (copied into place after the walk, F2451).
struct TreeStage<'a> {
    stage_dir: &'a ConfinedDir,
    tmp_dir: &'a ConfinedDir,
    programs: Vec<(String, String)>,
}

impl crate::archive::TreeSink for TreeStage<'_> {
    fn create(&mut self, parts: &[&str], exec: bool) -> io::Result<Box<dyn Write + '_>> {
        let Some((last, folders)) = parts.split_last() else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        let mut held: Option<ConfinedDir> = None;
        for f in folders {
            let next = held
                .as_ref()
                .unwrap_or(self.stage_dir)
                .subdir(OsStr::new(f), true)?;
            // Kept to the owner through the handle just opened (agent-224), so a path swapped in between is never changed.
            next.restrict_to_owner()?;
            held = Some(next);
        }
        let dir = held.as_ref().unwrap_or(self.stage_dir);
        if exec {
            // The program goes in later by a child process; its folder is made now, so that copy has where to go.
            let part = format!(".prog-{}", self.programs.len());
            let f = self.tmp_dir.create_new(OsStr::new(&part), 0o600)?;
            self.programs.push((part, parts.join("/")));
            return Ok(Box::new(f));
        }
        Ok(Box::new(dir.create_new(OsStr::new(last), 0o600)?))
    }
}

fn link(
    plan: &Plan,
    version: &str,
    version_path: &Path,
    launcher: &Path,
) -> Result<(), InstallError> {
    let program = plan.program_rel();
    let relative = Path::new("..")
        .join(&plan.name)
        .join(version)
        .join(&program);
    agora_platform::install_launcher(&version_path.join(&program), &relative, launcher)
        .map_err(|e| io_err(&e))
}

/// Keeps the new version and the one before it, removes every other version folder (only real folders, never a link, and never
/// the one the launcher resolves into).
fn prune(name_path: &Path, launcher: &Path, name: &str, new: &str, previous: Option<&str>) {
    for e in std::fs::read_dir(name_path).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with('.')
            || n == new
            || Some(n.as_str()) == previous
            || n == "current"
            || n == "exe"
        {
            continue;
        }
        if std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir()) {
            remove_version(launcher, name, &n, &e.path());
        }
    }
}

/// The verify's own HOME, in the install's temporary folder (`.tmp-<pid>/verify-home`).
const VERIFY_HOME: &str = "verify-home";

/// Runs `program args...` with a 10 second limit, an empty environment but a fixed safe `PATH` and `cwd` as its home and working
/// folder (a throwaway one beside the stage: no token or secret of the caller reaches it, and nothing it writes stays in the version
/// folder), stdin closed, and matches the first 4096 bytes of its output.
fn run_verify(
    program: &Path,
    verify: &Verify,
    cwd: &Path,
    limit: Duration,
) -> Result<(), InstallError> {
    let mut cmd = Command::new(program);
    cmd.args(&verify.args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", scrubbed_path())
        .env("HOME", cwd)
        .env("USERPROFILE", cwd)
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(root) = std::env::var_os("SystemRoot") {
        // Windows programs do not start without it; it names the system folder, not a secret.
        cmd.env("SystemRoot", root);
    }
    // A program just written can be "busy" for a moment when another thread forked while its file was still open for writing. The
    // installer no longer writes the program itself (F2451), but a writer not found yet is waited for, up to the verify's own limit.
    let tried = Instant::now();
    let mut child = loop {
        match cmd.spawn() {
            Ok(c) => break c,
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && tried.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                return err(Code::VerifyFailed, "cannot_run");
            }
        }
    };
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let mut streams = 0;
    for stream in [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        streams += 1;
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut head = Vec::new();
            let mut s = stream;
            let _ = (&mut s).take(4096).read_to_end(&mut head);
            let _ = tx.send(head);
            // Keep reading (and dropping) so a chatty program is never blocked on a full pipe.
            let _ = io::copy(&mut s, &mut io::sink());
        });
    }
    drop(tx);
    // t-14364: measured on the time awake, so a sleep during the check does not end it at the wake.
    let began = agora_platform::awake();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if agora_platform::awake().saturating_sub(began) >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return err(Code::Timeout, "verify");
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return err(Code::VerifyFailed, "wait"),
        }
    };
    let output = heads(&rx, streams, HEADS_WAIT);
    if !status.success() {
        return err(Code::VerifyFailed, "exit_status");
    }
    if verify.matches(&String::from_utf8_lossy(&output)) {
        Ok(())
    } else {
        err(Code::VerifyFailed, "no_match")
    }
}

/// How long, at most, the output's heads are waited for once the program ended: they come at once then, unless something it left
/// running still holds a stream.
const HEADS_WAIT: Duration = Duration::from_secs(2);

/// What the output's readers hand on once the program ended: one head per stream, each taken when it comes, at most `wait` in all
/// (a holder of a stream that the program left running). t-6564: taken up to a 500 ms silence before, so a reader the machine ran
/// late lost the output and a good install failed `no_match`.
fn heads(rx: &mpsc::Receiver<Vec<u8>>, streams: usize, wait: Duration) -> Vec<u8> {
    let end = Instant::now() + wait;
    let mut output = Vec::new();
    for _ in 0..streams {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(part) => output.extend_from_slice(&part),
            Err(_) => break,
        }
    }
    output
}

fn scrubbed_path() -> String {
    agora_platform::safe_search_path()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod lock_open_tests {
    use super::*;

    /// Codex's re-review of #934: two callers both find `.lock` with a second name; the other one removes the `.lock.stale-*` name
    /// first, so this caller's cleanup removes nothing. It must still open the lock again rather than fail with its first refusal.
    #[test]
    fn a_caller_whose_cleanup_found_the_old_name_already_gone_still_opens_the_lock() {
        let agents = std::env::temp_dir().join(format!("agora-lock-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&agents);
        std::fs::create_dir_all(&agents).unwrap();
        // `.lock` has one name again (the other caller removed `.lock.stale-*`); this caller's first open had been refused.
        std::fs::write(agents.join(".lock"), "").unwrap();
        let first = std::cell::Cell::new(true);
        let open = || {
            if first.replace(false) {
                Err(io::Error::new(io::ErrorKind::InvalidInput, "a link"))
            } else {
                agora_platform::open_lock_private(&agents.join(".lock"))
            }
        };
        // The file is closed before the folder goes (Windows cannot remove a lock file while it is open).
        let opened = open_lock(&agents, &open).map(drop);
        let _ = std::fs::remove_dir_all(&agents);
        assert!(opened.is_ok(), "{opened:?}");
    }

    /// An I/O failure whose kind says nothing (a sharing violation on Windows) keeps the system's error number in its detail.
    #[test]
    fn an_io_failure_of_no_known_kind_keeps_its_error_number() {
        assert_eq!(
            io_detail(&io::Error::from_raw_os_error(999_999)),
            "uncategorized_999999"
        );
        assert_eq!(
            io_detail(&io::Error::from(io::ErrorKind::NotFound)),
            "notfound"
        );
        assert_eq!(io_detail(&io::Error::other("x")), "other");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod heads_tests {
    use super::*;

    /// t-6564: the output of a verify that ended is taken from a reader the machine runs late, and a stream whose head never comes
    /// (a holder the program left running) is not waited for past the limit.
    #[test]
    fn a_late_readers_head_is_taken_and_a_missing_one_is_not_waited_for_past_the_limit() {
        let (tx, rx) = mpsc::channel();
        tx.send(b"fake-agent ".to_vec()).unwrap();
        let late = tx.clone();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(800));
            late.send(b"2.0.0".to_vec()).unwrap();
        });
        assert_eq!(heads(&rx, 2, Duration::from_secs(30)), b"fake-agent 2.0.0");
        reader.join().unwrap();

        let started = Instant::now();
        assert_eq!(heads(&rx, 2, Duration::from_millis(300)), b"");
        tx.send(b"one".to_vec()).unwrap();
        assert_eq!(heads(&rx, 2, Duration::from_millis(300)), b"one");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod rollback_launcher_tests {
    use super::*;

    /// Codex review of #1027: a launcher this attempt made is removed by a rollback on every platform, a copy as well as a link.
    /// `launcher_uses` reads only links, so the old criterion left a copy (Windows) under a new name behind. Needs no shell scripts.
    #[test]
    fn a_launcher_copy_this_attempt_made_is_removed_and_one_that_was_there_is_kept() {
        let bin =
            std::env::temp_dir().join(format!("agora-rollback-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&bin).unwrap();
        let copy = bin.join("fake-agent-two");
        std::fs::write(&copy, b"a copy of the program").unwrap();
        // No version folder holds this copy's bytes, so nothing tells its version.
        assert!(!launcher_uses(&copy, "fake-agent", "2.0.0"));
        remove_new_launcher(&copy, "fake-agent", "2.0.0", false);
        assert!(copy.exists(), "a copy this attempt did not make is kept");
        remove_new_launcher(&copy, "fake-agent", "2.0.0", true);
        assert!(!copy.exists(), "a copy this attempt made is removed");
        let _ = std::fs::remove_dir_all(&bin);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod list_state_handle_tests {
    use super::*;

    #[test]
    fn overlapping_first_party_keeps_preserve_the_newest_signed_list() {
        use agora_protocol::{release::AGENT_LIST_NAMESPACE, sshsig};
        use ring::signature::{Ed25519KeyPair, KeyPair};

        let home =
            std::env::temp_dir().join(format!("agora-first-party-lock-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let signer = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
        let mut blob = Vec::new();
        for part in [sshsig::KEY_TYPE.as_bytes(), signer.public_key().as_ref()] {
            blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
            blob.extend_from_slice(part);
        }
        let key = sshsig::PublicKey::parse(&format!(
            "{} {}",
            sshsig::KEY_TYPE,
            sshsig::base64_encode(&blob)
        ))
        .unwrap();
        let signed = |version| {
            let mut list: serde_json::Value = serde_json::from_str(include_str!(
                "../tests/fixtures/agent-list/fake-first-party-v1.json"
            ))
            .unwrap();
            list["version"] = serde_json::json!(version);
            let payload = list.to_string();
            let bytes = sshsig::signed_data(
                AGENT_LIST_NAMESPACE,
                b"",
                b"sha512",
                &sshsig::sha512(payload.as_bytes()),
            );
            let sig = sshsig::armour(
                &key.blob(),
                AGENT_LIST_NAMESPACE,
                signer.sign(&bytes).as_ref(),
            );
            (payload, sig)
        };
        let (p8, s8) = signed(8);
        let (p10, s10) = signed(10);
        let (p12, s12) = signed(12);
        keep_first_party(&home, &p8, &s8, &key, 1_000).unwrap();
        assert_eq!(peek_first_party(&home, &key, 1_000).unwrap().version, 8);

        let keep_newer = || keep_first_party(&home, &p12, &s12, &key, 1_000).unwrap();
        let mut overlapped = false;
        let first = keep_first_party_with(FirstParty::One, &home, &p10, &s10, &key, 1_000, || {
            let (root, _) = open_agents(&home).unwrap();
            let probe = root.open_lock(OsStr::new(".lock")).unwrap();
            match probe.try_lock() {
                Ok(()) => {
                    // Finish the other writer at this exact point if the first writer left the lock free.
                    drop(probe);
                    keep_newer();
                    overlapped = true;
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(e) => panic!("could not probe the install lock: {e}"),
            }
        });
        if !overlapped {
            assert_eq!(first.unwrap().version, 10);
            keep_newer();
        }
        let kept = peek_first_party(&home, &key, 1_000).map(|list| list.version);
        let stale = keep_first_party(&home, &p10, &s10, &key, 1_000);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(
            kept.map_err(|e| e.detail),
            Ok(12),
            "the newest signed list must still open"
        );
        assert_eq!(stale.unwrap_err().detail, "rollback");
    }

    /// ADR-0142 Amendment C: the second list is kept in its own file under its own record, opens only as itself, and a node holding
    /// it offers from it; one that cannot open it now offers from the first, which it never replaced.
    #[test]
    fn the_second_list_is_kept_apart_and_offered_first_without_taking_the_first_away() {
        use agora_protocol::{release, sshsig};
        use ring::signature::{Ed25519KeyPair, KeyPair};

        let home = std::env::temp_dir().join(format!("agora-first-party-2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let signer = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
        let mut blob = Vec::new();
        for part in [sshsig::KEY_TYPE.as_bytes(), signer.public_key().as_ref()] {
            blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
            blob.extend_from_slice(part);
        }
        let key = sshsig::PublicKey::parse(&format!(
            "{} {}",
            sshsig::KEY_TYPE,
            sshsig::base64_encode(&blob)
        ))
        .unwrap();
        let sign = |payload: &str, ns: &str| {
            let bytes =
                sshsig::signed_data(ns, b"", b"sha512", &sshsig::sha512(payload.as_bytes()));
            sshsig::armour(&key.blob(), ns, signer.sign(&bytes).as_ref())
        };
        let mut one: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/agent-list/fake-first-party-v1.json"
        ))
        .unwrap();
        one["version"] = serde_json::json!(8);
        let one = one.to_string();
        let mut two: serde_json::Value = serde_json::from_str(&one).unwrap();
        two["version"] = serde_json::json!(20);
        two["format"] = serde_json::json!(2);
        let two = two.to_string();
        let (s1, s2) = (
            sign(&one, release::AGENT_LIST_NAMESPACE),
            sign(&two, release::AGENT_LIST_2_NAMESPACE),
        );
        keep_first_party(&home, &one, &s1, &key, 1_000).unwrap();
        // Each list only as itself: the first's bytes or signature never keep a second list, nor the other way round.
        assert!(keep_first_party_2(&home, &one, &s1, &key, 1_000).is_err());
        assert!(keep_first_party_2(&home, &two, &s1, &key, 1_000).is_err());
        assert!(keep_first_party(&home, &two, &s2, &key, 1_000).is_err());
        assert_eq!(load_offered(&home, Some(&key), 1_000).unwrap().version, 8);
        keep_first_party_2(&home, &two, &s2, &key, 1_000).unwrap();
        assert!(FirstParty::Two.path(&home).is_file());
        assert!(agents_dir(&home).join(FIRST_PARTY_2_STATE_NAME).is_file());
        assert_eq!(load_offered(&home, Some(&key), 1_000).unwrap().version, 20);
        // The first's own record is its own: version 8 still opens, though the second is at 20.
        assert_eq!(peek_first_party(&home, &key, 1_000).unwrap().version, 8);
        // A second list that no longer opens: the node offers from the first again.
        std::fs::write(FirstParty::Two.path(&home), b"{}").unwrap();
        assert_eq!(load_offered(&home, Some(&key), 1_000).unwrap().version, 8);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// #1000: the lock, the read and the replace of `list-state.json` all go through the one `agents` folder held open, so a folder
    /// put in its place after it was opened is neither locked, read nor written. Here the real record says 2, an empty decoy `agents`
    /// replaces the folder once it is held, and list 3 is recorded: in the held (real) folder, under its lock, never in the decoy.
    #[test]
    fn the_record_is_read_and_replaced_in_the_held_folder_not_one_put_in_its_place() {
        let home =
            std::env::temp_dir().join(format!("agora-list-state-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        remember_list_version(&home, 2).unwrap();
        let agents = agents_dir(&home);
        let aside = home.join("agents-held");
        let swapped = std::cell::Cell::new(false);
        let swap = || {
            // A system that does not rename a folder held open: nothing to test there.
            if std::fs::rename(&agents, &aside).is_ok() {
                std::fs::create_dir(&agents).unwrap();
                swapped.set(true);
            }
        };
        let result = remember_list_version_with(&home, LIST_STATE_NAME, 3, &swap);
        if swapped.get() {
            let decoy = agents.join("list-state.json");
            let held = aside.join("list-state.json");
            let outcome = (
                result.map_err(|e| e.detail),
                decoy.exists(),
                agents.join(".lock").exists(),
                std::fs::read_to_string(&held).ok(),
                aside.join(".lock").exists(),
            );
            let _ = std::fs::remove_dir_all(&home);
            assert_eq!(
                outcome,
                (
                    Ok(()),
                    false,
                    false,
                    Some("{\"version\":3}\n".to_string()),
                    true
                )
            );
        } else {
            let _ = std::fs::remove_dir_all(&home);
        }
    }

    #[test]
    fn f457_split_url_rejects_plus_in_port() {
        assert!(split_url("https://example.com:+443/agent.tar.gz").is_err());
        assert_eq!(
            split_url("https://example.com:8443/agent.tar.gz").unwrap(),
            ("example.com".into(), 8443)
        );
    }
}
