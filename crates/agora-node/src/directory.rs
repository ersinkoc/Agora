//! Selected directories and portable project identity (ADR-0052). No Git mutation on directory launches.
use agora_core::ProjectId;
use agora_protocol::{v1, Error, ErrorCode};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const METADATA: &str = ".agent-project.json";
/// The owner-confirmed folder bindings ([`Bindings`]), in the node's worktree folder.
pub const BINDINGS_FILE: &str = ".directory-bindings.json";

/// The folder's confirmation could not be written: a disk without room is said as what it is (t-13332), so a person knows what to do.
fn not_kept(e: &std::io::Error) -> Error {
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    if matches!(e.kind(), StorageFull | QuotaExceeded) {
        return Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "disk")
            .with("limit", 0);
    }
    invalid("directory.bindings")
}

pub fn invalid(field: &'static str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

pub fn inspect(
    path: &str,
    node: &str,
    create_identity: bool,
) -> Result<(v1::DirectoryInfo, ProjectId), Error> {
    inspect_found(path, node, create_identity, None)
}

/// [`inspect`] with Git's answer for the same folder in `found`, asked a moment ago within one look, so that Git is not started again
/// for the same question (t-15598: each start costs 0.1 to 0.4 s on a loaded Windows machine). `found` is used for that one call only
/// and never kept; whoever passes it checks afterwards that the folder is still the one it asked about.
pub(crate) fn inspect_found(
    path: &str,
    node: &str,
    create_identity: bool,
    found: Option<Result<crate::git::CheckoutInfo, crate::git::GitError>>,
) -> Result<(v1::DirectoryInfo, ProjectId), Error> {
    if path.is_empty() || path.len() > 4096 || path.contains('\0') {
        return Err(invalid("directory.path"));
    }
    let path = agora_platform::canonicalize_plain(std::path::Path::new(path))
        .map_err(|_| invalid("directory.path"))?;
    // The folder is answered, identified and later launched in as text: a real path that is not UTF-8 would be spelled lossily, the
    // same as another folder (`a\xff` and `a\u{FFFD}`), and a launch for it would start in that other folder, so it is refused.
    if !path.is_dir() || path.to_str().is_none() {
        return Err(invalid("directory.path"));
    }
    // Git and the OS may spell the same root differently (Windows extended paths, macOS temp aliases).
    // Use canonical paths on both sides before computing a selected subdirectory's relative path.
    let checkout = match found.unwrap_or_else(|| crate::git::discover_checkout(&path)) {
        Ok(mut checkout) => {
            checkout.root = agora_platform::canonicalize_plain(&checkout.root)
                .map_err(|_| invalid("directory.git_root"))?;
            Some(checkout)
        }
        // Not known is not "no checkout": the folder would get another identity (t-13471).
        Err(e @ crate::git::GitError::NoRoom { .. }) => return Err(e.to_protocol()),
        Err(_) => None,
    };
    let root = checkout
        .as_ref()
        .map_or(path.as_path(), |c| c.root.as_path());
    let metadata = root.join(METADATA);
    clear_leftovers(root);
    if create_identity && !metadata.exists() {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes).map_err(|_| invalid("directory.randomness"))?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let id = format!(
            "{}-{}-{}-{}-{}",
            &h[..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..]
        );
        let text = serde_json::to_vec_pretty(&serde_json::json!({"project_id": id}))
            .map_err(|_| invalid("directory.metadata"))?;
        place_new(&metadata, &text, &h).map_err(|_| invalid("directory.metadata"))?;
    }
    let portable = read_portable(root)?;
    let is_portable = portable.is_some();
    let project = portable.unwrap_or_else(|| {
        checkout.as_ref().map_or_else(
            || ProjectId::directory(node, &path.to_string_lossy()),
            |c| c.project.clone(),
        )
    });
    // Only the branch is shown, so only the branch is asked: a whole `status` here cost two to four more git processes per start (about
    // a second each on Windows) and its answer was thrown away.
    let branch = checkout.as_ref().map_or(String::new(), |_| {
        crate::git::refs_only(root)
            .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map_or(String::new(), |o| {
                String::from_utf8_lossy(&o.stdout).trim().to_string()
            })
    });
    Ok((
        v1::DirectoryInfo {
            path: path.to_string_lossy().into_owned(),
            project_id: project.to_string(),
            git_root: checkout.map_or(String::new(), |c| c.root.to_string_lossy().into_owned()),
            branch,
            portable: is_portable,
            previous_project_id: String::new(),
        },
        project,
    ))
}

/// The portable project id (ADR-0052) that `root`'s `.agent-project.json` gives, `None` without the file; an error for a file that is
/// not one (a link, too large, not JSON, no valid `project_id`). Read without following a link and never past 4 KiB.
pub fn read_portable(root: &Path) -> Result<Option<ProjectId>, Error> {
    let metadata = root.join(METADATA);
    Ok(match std::fs::symlink_metadata(&metadata) {
        Ok(meta) => {
            if !meta.is_file() || meta.len() > 4096 {
                return Err(invalid("directory.metadata"));
            }
            // Whoever works in the folder can swap the checked file for a link (to `/dev/zero`, a FIFO, a file elsewhere) before it
            // is read, so it is opened as itself without waiting (a link there is refused, never followed), checked again on the
            // open handle (a regular file within the limit), and read through that handle, never more than the limit even if it grows.
            use std::io::Read;
            let file = agora_platform::open_read_no_follow(&metadata).map_err(|e| {
                if agora_platform::out_of_open_files(&e) {
                    crate::git::no_open_files()
                } else {
                    invalid("directory.metadata")
                }
            })?;
            let meta = file.metadata().map_err(|_| invalid("directory.metadata"))?;
            if !meta.is_file() || meta.len() > 4096 {
                return Err(invalid("directory.metadata"));
            }
            let mut bytes = Vec::new();
            file.take(4097)
                .read_to_end(&mut bytes)
                .map_err(|_| invalid("directory.metadata"))?;
            if bytes.len() > 4096 {
                return Err(invalid("directory.metadata"));
            }
            let value: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|_| invalid("directory.metadata"))?;
            let id = value
                .get("project_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| invalid("directory.metadata"))?;
            Some(ProjectId::portable(id).map_err(|_| invalid("directory.project_id"))?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(invalid("directory.metadata")),
    })
}

/// ADR-0052 Amendment A (option A, 2026-12-03): the project of a checkout the node itself works from (a node's own project, the
/// checkout a worktree is made from): the id its root's `.agent-project.json` gives, as `directory.inspect` answers for the same
/// folder, else the checkout's own id. A file that cannot be read keeps the checkout's id (the window refuses that folder anyway).
pub fn checkout_project(checkout: &crate::git::CheckoutInfo) -> ProjectId {
    read_portable(&checkout.root)
        .ok()
        .flatten()
        .unwrap_or_else(|| checkout.project.clone())
}

/// Places `text` at `path` as a new file, whole or not at all, and never over a file (or link) already there: an existing one is
/// kept and is not an error. It is written and synced beside `path` under a name of its own (`unique`, see [`leftover`]), then moved
/// into place by a rename that refuses to replace ([`agora_platform::rename_no_replace`]), so the file never has two names (#1150:
/// a file created empty and written after, as before, was left empty by a node killed in between, and refused the folder until
/// someone removed it). Where that rename is not supported it is linked into place, which never replaces either, and the name beside
/// it removed; where hard links are not supported or not allowed (FAT, some network shares) it is created in place and written, as
/// before.
fn place_new(path: &Path, text: &[u8], unique: &str) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let create_new = |at: &Path| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(at)
    };
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{unique}.tmp"));
    let beside = path.with_file_name(name);
    let mut f = create_new(&beside)?;
    let written = f.write_all(text).and_then(|()| f.sync_all());
    drop(f);
    let moved = written.and_then(|()| agora_platform::rename_no_replace(&beside, path));
    match moved {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::Unsupported => {}
        Err(e) => {
            let _ = std::fs::remove_file(&beside);
            return if e.kind() == ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(e)
            };
        }
    }
    // Two names until the one beside is removed; one left by a node killed here is removed by the next look ([`clear_leftovers`]).
    let linked = std::fs::hard_link(&beside, path);
    let _ = std::fs::remove_file(&beside);
    match linked {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::Unsupported | ErrorKind::PermissionDenied
            ) =>
        {
            match create_new(path) {
                Ok(mut f) => f
                    .write_all(text)
                    .and_then(|()| f.sync_all())
                    .inspect_err(|_| {
                        let _ = std::fs::remove_file(path);
                    }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}

/// How old a [`leftover`] must be before [`clear_leftovers`] removes it: older than any placing still under way.
const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether `name` is one [`place_new`] gives the identity file while placing it: `.agent-project.json.<32 lowercase hex>.tmp`.
fn leftover(name: &str) -> bool {
    name.strip_prefix(METADATA)
        .and_then(|r| r.strip_prefix('.'))
        .and_then(|r| r.strip_suffix(".tmp"))
        .is_some_and(|hex| {
            hex.len() == 32
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// #1150: removes from `root` what a node stopped while placing the identity file left there ([`leftover`] names only, regular
/// files only, never a link, and only once [`LEFTOVER_AGE`] old, so a placing under way keeps its file). Where the file was linked
/// into place, such a name is a second name of it, which a confined start on Windows refuses (a writable file with more than one
/// name). Removing a name never touches the file another name keeps.
fn clear_leftovers(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_name().to_str().is_some_and(leftover) {
            continue;
        }
        let path = e.path();
        let old = std::fs::symlink_metadata(&path).is_ok_and(|m| {
            m.is_file()
                && m.modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age >= LEFTOVER_AGE)
        });
        if old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Persisted owner-confirmed associations. Paths never silently switch logical project after metadata changes.
#[derive(Default)]
pub struct Bindings {
    path: PathBuf,
    ids: std::collections::BTreeMap<String, String>,
    valid: bool,
}
impl Bindings {
    pub fn load(path: PathBuf) -> Self {
        let (ids, valid) = match std::fs::read(&path) {
            // ADR-0115: an id confirmed before is read folded, so a repository on a case-insensitive host whose remote this node
            // now folds is the same project (no "identity changed"); the next confirmation writes the file back folded.
            Ok(bytes) => {
                match serde_json::from_slice::<std::collections::BTreeMap<String, String>>(&bytes) {
                    Ok(ids) => (
                        ids.into_iter()
                            .map(|(path, id)| {
                                let id = agora_core::fold_project_id(&id).into_owned();
                                (path, id)
                            })
                            .collect(),
                        true,
                    ),
                    Err(_) => (Default::default(), false),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Default::default(), true),
            Err(_) => (Default::default(), false),
        };
        Self { path, ids, valid }
    }
    /// t-6016: whether the owner confirmed a folder of `project` here (a folder-launched project); compared folded, as the ids are
    /// kept. A file that could not be read confirms nothing.
    /// ADR-0172: the folders the owner confirmed for `project` (compared folded); none when the file could not be read.
    pub fn folders_of(&self, project: &str) -> Vec<PathBuf> {
        let project = agora_core::fold_project_id(project);
        if !self.valid {
            return Vec::new();
        }
        self.ids
            .iter()
            .filter(|(_, id)| **id == *project)
            .map(|(path, _)| PathBuf::from(path))
            .collect()
    }

    pub fn has_project(&self, project: &str) -> bool {
        let project = agora_core::fold_project_id(project);
        self.valid && self.ids.values().any(|id| *id == *project)
    }

    /// t-19118: each project the owner confirmed a folder of here (folded), also of a folder that is gone since: it was the owner's word.
    /// None when the file could not be read.
    pub fn projects(&self) -> std::collections::BTreeSet<String> {
        if !self.valid {
            return Default::default();
        }
        self.ids
            .values()
            .map(|id| agora_core::fold_project_id(id).into_owned())
            .collect()
    }

    pub fn previous(&self, info: &v1::DirectoryInfo) -> String {
        self.ids
            .get(&info.path)
            .filter(|p| !agora_core::same_project(p, &info.project_id))
            .cloned()
            .unwrap_or_default()
    }
    pub fn confirm(&mut self, info: &v1::DirectoryInfo) -> Result<(), Error> {
        if !self.valid {
            return Err(invalid("directory.bindings"));
        }
        let mut ids = self.ids.clone();
        ids.insert(info.path.clone(), info.project_id.clone());
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| not_kept(&e))?;
        }
        let bytes = serde_json::to_vec(&ids).map_err(|_| invalid("directory.bindings"))?;
        agora_platform::write_private(&self.path, &bytes).map_err(|e| not_kept(&e))?;
        self.ids = ids;
        Ok(())
    }
}

/// The project the node itself knows `requested` to belong to, for a device limited to some projects (ADR-0049, ADR-0053): the
/// project of the nearest folder that is `requested` or contains it among the owner-confirmed folders in `bindings_file` (written by
/// launches) and the registered checkouts in `projects` (`(id, root)`), compared as canonical paths. A registered project's id or name
/// (what `directory.inspect` also accepts; an id before a name, a shared name for none) names its root. `None`: a folder the node knows for no project. What a folder
/// itself claims (its metadata) is never asked here, so a copied identity cannot place a folder in a project; a registered project's id
/// is read from its root's `.agent-project.json` once, when the owner's node starts with it (ADR-0052 Amendment A), so it is the owner's.
pub fn known_project(
    bindings_file: &Path,
    projects: &[(String, String, PathBuf)],
    requested: &str,
) -> Option<String> {
    // As `directory.inspect` resolves it (`control::resolve_in`): an id wins over a name, and a name two projects share names
    // neither, so the project checked here is always the one the action reads.
    if let Some((id, _, _)) = projects.iter().find(|(id, _, _)| id == requested) {
        return Some(id.clone());
    }
    let mut named = projects.iter().filter(|(_, name, _)| name == requested);
    match (named.next(), named.next()) {
        (Some((id, _, _)), None) => return Some(id.clone()),
        (Some(_), Some(_)) => return None,
        _ => {}
    }
    if requested.is_empty() || requested.len() > 4096 || requested.contains('\0') {
        return None;
    }
    let path = agora_platform::canonicalize_plain(Path::new(requested)).ok()?;
    known_project_at(bindings_file, projects, &path)
}

/// ADR-0171 (t-5890 step 3): as [`known_project`] for a folder's real path as the node already has it (an open handle's), placed as
/// it is and never resolved again. The known roots are the node's own, canonical as [`known_project`] compares them.
pub fn known_project_at(
    bindings_file: &Path,
    projects: &[(String, String, PathBuf)],
    path: &Path,
) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    // Spelled as the roots are (on Windows a handle's path may carry the verbatim prefix); no file system lookup.
    let path = agora_platform::plain_spelling(path.to_path_buf());
    let bindings = Bindings::load(bindings_file.to_path_buf());
    if !bindings.valid {
        return None;
    }
    let roots = projects.iter().filter_map(|(id, _, root)| {
        Some((agora_platform::canonicalize_plain(root).ok()?, id.clone()))
    });
    let found: Vec<(usize, String)> = bindings
        .ids
        .iter()
        .map(|(p, id)| (PathBuf::from(p), id.clone()))
        .chain(roots)
        .filter(|(known, _)| path.starts_with(known))
        .map(|(known, id)| (known.components().count(), id))
        .collect();
    let nearest = found.iter().map(|(depth, _)| *depth).max()?;
    let mut ids = found
        .into_iter()
        .filter(|(d, _)| *d == nearest)
        .map(|(_, id)| id);
    let id = ids.next()?;
    // The same folder known as two projects (its identity changed): the node cannot say which, so neither.
    ids.all(|other| other == id).then_some(id)
}

/// Most folders one `directory.list` answer carries (ADR-0053); more are reported as `truncated`.
pub const MAX_LISTED: usize = 500;
/// Most folder names one listing reads before it sorts and cuts to [`MAX_LISTED`] (`truncated` when there are more).
const MAX_READ: usize = 50_000;

/// Where a folder listing may look and what it must keep out of sight: the user's home folder (an empty `path` means it) and the
/// node's own folders (ADR-0052's refusals, [`crate::sandbox::private_folder`]). Canonical paths as `std::fs::canonicalize` spells
/// them, which is how the folder being listed is compared with them.
pub struct ListScope<'a> {
    pub home: Option<&'a Path>,
    pub node_home: &'a Path,
    pub worktree_root: &'a Path,
    /// A slow volume answers with what it listed by then (`truncated`).
    pub budget: std::time::Duration,
}

/// The folders directly inside `requested` (ADR-0053 `directory.list`): names and whether each holds a `.git`, sorted, at most
/// [`MAX_LISTED`], never a file, a link, a secret folder or the node's own folder. The folder is listed through the handle that was
/// opened and checked to be the folder asked for, so a folder swapped for a link in between cannot redirect the listing (#326, #333).
pub fn list(requested: &str, scope: &ListScope<'_>) -> Result<v1::DirectoryEntries, Error> {
    if requested.len() > 4096 || requested.contains('\0') {
        return Err(invalid("directory.path"));
    }
    let asked = if requested.is_empty() {
        scope
            .home
            .map(Path::to_path_buf)
            .ok_or_else(|| invalid("directory.path"))?
    } else {
        PathBuf::from(requested)
    };
    if !asked.is_absolute() {
        return Err(invalid("directory.path"));
    }
    // Everything below is decided on the folder the open handle holds, never on a second look at the path: a link swapped in
    // between two looks could otherwise pass the check on one folder and list another.
    let real = std::fs::canonicalize(&asked).map_err(|_| invalid("directory.path"))?;
    let handle = agora_platform::open_dir(&real).map_err(|_| invalid("directory.path"))?;
    let opened = agora_platform::opened_path(&handle).map_err(|_| invalid("directory.path"))?;
    if opened != real {
        return Err(invalid("directory.path"));
    }
    if crate::sandbox::private_folder(&opened, scope.home, scope.node_home, scope.worktree_root) {
        return Err(invalid("directory.protected"));
    }
    let start = std::time::Instant::now();
    let mut names = Vec::new();
    let mut truncated = false;
    // Every folder is read (within the time budget) and only then sorted and cut, so the answer is the first `MAX_LISTED` by name,
    // not whichever the file system happened to give first.
    agora_platform::visit_dir(&handle, |item: agora_platform::DirItem| {
        // The time budget bounds the read; this bounds what a huge folder can make the node hold (same size as the watcher's budget).
        if names.len() >= MAX_READ || start.elapsed() > scope.budget {
            truncated = true;
            return std::ops::ControlFlow::Break(());
        }
        // `is_dir` does not follow links: a link to a folder is not listed. A repository's own `.git` is bookkeeping, not a place to
        // start an agent (it is shown as `is_git` on its folder instead), as `files.list` hides it.
        if item.is_dir
            && item.name != ".git"
            && !crate::sandbox::private_folder(
                &opened.join(&item.name),
                scope.home,
                scope.node_home,
                scope.worktree_root,
            )
        {
            names.push(item.name);
        }
        std::ops::ControlFlow::Continue(())
    })
    .map_err(|_| invalid("directory.path"))?;
    names.sort();
    if names.len() > MAX_LISTED {
        names.truncate(MAX_LISTED);
        truncated = true;
    }
    let entries = names
        .into_iter()
        .map(|name| v1::DirectoryEntry {
            is_git: std::fs::symlink_metadata(opened.join(&name).join(".git")).is_ok(),
            name: name.to_string_lossy().into_owned(),
        })
        .collect();
    // Spelled the way people and programs expect (no `\\?\\` on Windows), as `directory.inspect` answers.
    let shown = agora_platform::canonicalize_plain(&opened).unwrap_or_else(|_| opened.clone());
    Ok(v1::DirectoryEntries {
        path: shown.to_string_lossy().into_owned(),
        parent: shown
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        entries,
        truncated,
    })
}

/// Canonical signature format: domain + NUL-separated UTF-8 fields; no field may contain NUL.
#[allow(clippy::too_many_arguments)] // The arguments are the independently bound canonical wire fields.
pub fn signed_message(
    node: &str,
    operation: &str,
    path: &str,
    kind: &str,
    project: &str,
    option: bool,
    identity_change: bool,
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let fields = [
        node,
        operation,
        path,
        kind,
        project,
        if option { "1" } else { "0" },
        if identity_change { "1" } else { "0" },
        nonce,
    ];
    let mut out = b"directory-action-v1".to_vec();
    for f in fields {
        out.push(0);
        out.extend_from_slice(f.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(expires.to_string().as_bytes());
    out
}

/// ADR-0059: a list as signed: its count, then each item as `:<byte length>:<bytes>` (`["a","b"]` is `2:1:a:1:b`, `["a,b"]` is
/// `1:3:a,b`), so no two different lists sign the same bytes whatever their items contain.
/// ADR-0064 decision 3: what a device signs for a `workspaces.clean`: its own domain, the paths as a length-prefixed list in the order
/// sent, and the two flags (docs/specs/protocol.md, "Workspace clean-up"), so a hub can neither add, drop nor reorder a path nor turn
/// a dry run into a removal.
pub fn workspaces_clean_signed_message(
    node: &str,
    paths: &[String],
    build_output_only: bool,
    dry_run: bool,
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let paths = signed_list(paths);
    let fields = [
        node,
        paths.as_str(),
        if build_output_only { "1" } else { "0" },
        if dry_run { "1" } else { "0" },
        nonce,
    ];
    let mut out = b"workspaces-clean-v1".to_vec();
    for f in fields {
        out.push(0);
        out.extend_from_slice(f.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(expires.to_string().as_bytes());
    out
}

pub fn signed_list(items: &[String]) -> String {
    let mut out = items.len().to_string();
    for i in items {
        out.push(':');
        out.push_str(&i.len().to_string());
        out.push(':');
        out.push_str(i);
    }
    out
}

/// ADR-0059: what a device signs for an `agent.launch` that chose launch options: the `directory-action-v1` launch fields under the
/// domain `directory-action-v3`, then the chosen ids and the ids whose "act without asking" confirmation the window showed and the
/// user accepted, as two [`signed_list`]s, before the nonce. A launch without either keeps [`signed_message`], so a signature can
/// neither gain nor lose an option or a confirmation. Shared test vectors: `schema/fixtures/signing/directory-action-v3.json`.
#[allow(clippy::too_many_arguments)]
pub fn launch_signed_message(
    node: &str,
    path: &str,
    kind: &str,
    project: &str,
    separate_worktree: bool,
    identity_change: bool,
    launch_options: &[String],
    confirmed: &[String],
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let (options, confirmed) = (signed_list(launch_options), signed_list(confirmed));
    let fields = [
        node,
        "launch",
        path,
        kind,
        project,
        if separate_worktree { "1" } else { "0" },
        if identity_change { "1" } else { "0" },
        options.as_str(),
        confirmed.as_str(),
        nonce,
    ];
    let mut out = b"directory-action-v3".to_vec();
    for f in fields {
        out.push(0);
        out.extend_from_slice(f.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(expires.to_string().as_bytes());
    out
}

/// ADR-0066: a list of `(id, value)` pairs as signed: its count, then each pair as `:<id byte length>:<id>:<value byte length>:<value>`
/// (`[("model","x")]` is `1:5:model:1:x`), in the order given, so a settings list can be neither added to, changed nor reordered
/// without changing the bytes, and no two different lists sign the same bytes.
pub fn signed_pairs(items: &[(String, String)]) -> String {
    let mut out = items.len().to_string();
    for (id, value) in items {
        for part in [id, value] {
            out.push(':');
            out.push_str(&part.len().to_string());
            out.push(':');
            out.push_str(part);
        }
    }
    out
}

/// ADR-0066: what a device signs for an `agent.launch` that chose launch settings (model, effort, ...): the `directory-action-v3`
/// fields under the domain `directory-action-v4`, then the settings as a [`signed_pairs`] list before the nonce. A launch with settings
/// is signed only this way (a v1 or v3 signature over the same launch fails), and one without keeps [`launch_signed_message`] or
/// [`signed_message`], so a signature can neither gain nor lose a setting. Shared test vectors:
/// `schema/fixtures/signing/directory-action-v4.json`.
#[allow(clippy::too_many_arguments)]
pub fn launch_signed_message_v4(
    node: &str,
    path: &str,
    kind: &str,
    project: &str,
    separate_worktree: bool,
    identity_change: bool,
    launch_options: &[String],
    confirmed: &[String],
    settings: &[(String, String)],
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let (options, confirmed, settings) = (
        signed_list(launch_options),
        signed_list(confirmed),
        signed_pairs(settings),
    );
    let fields = [
        node,
        "launch",
        path,
        kind,
        project,
        if separate_worktree { "1" } else { "0" },
        if identity_change { "1" } else { "0" },
        options.as_str(),
        confirmed.as_str(),
        settings.as_str(),
        nonce,
    ];
    let mut out = b"directory-action-v4".to_vec();
    for f in fields {
        out.push(0);
        out.extend_from_slice(f.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(expires.to_string().as_bytes());
    out
}

/// ADR-0134 decision 4 (M3.10): what a device signs for an `agent.launch` that chose an account (`AgentLaunch.account_id`, an id or
/// `none`): the [`launch_signed_message_v4`] fields under the domain `directory-action-v5` (options and settings as length-prefixed
/// lists, `0` when empty), then the account as sent, before the nonce. A launch with an account is signed only this way, and one without
/// keeps v1, v3 or v4, so a signature can neither gain, lose nor swap an account. Shared test vectors:
/// `schema/fixtures/signing/directory-action-v5.json`.
#[allow(clippy::too_many_arguments)]
pub fn launch_signed_message_v5(
    node: &str,
    path: &str,
    kind: &str,
    project: &str,
    separate_worktree: bool,
    identity_change: bool,
    launch_options: &[String],
    confirmed: &[String],
    settings: &[(String, String)],
    account: &str,
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let v4 = launch_signed_message_v4(
        node,
        path,
        kind,
        project,
        separate_worktree,
        identity_change,
        launch_options,
        confirmed,
        settings,
        nonce,
        expires,
    );
    // The v4 bytes are `directory-action-v4 \0 ... settings \0 nonce \0 expires`: the domain is renamed and the account goes in before
    // the nonce, which is cut off with the expiry and put back after it.
    let tail = format!("\0{nonce}\0{expires}");
    let head = &v4[b"directory-action-v4".len()..v4.len() - tail.len()];
    let mut out = b"directory-action-v5".to_vec();
    out.extend_from_slice(head);
    out.push(0);
    out.extend_from_slice(account.as_bytes());
    out.extend_from_slice(tail.as_bytes());
    out
}

/// ADR-0154: what a device signs for an `agent.launch` that picked an earlier session (`AgentLaunch.resume_session_id`): the
/// [`launch_signed_message_v5`] fields under the domain `directory-action-v6` (the account as sent, empty when none was chosen), then the
/// session id as sent, before the nonce. A launch with a session is signed only this way, and one without keeps v1, v3, v4 or v5, so a
/// signature can neither gain, lose nor swap a session. Shared test vectors: `schema/fixtures/signing/directory-action-v6.json`.
#[allow(clippy::too_many_arguments)]
pub fn launch_signed_message_v6(
    node: &str,
    path: &str,
    kind: &str,
    project: &str,
    separate_worktree: bool,
    identity_change: bool,
    launch_options: &[String],
    confirmed: &[String],
    settings: &[(String, String)],
    account: &str,
    session: &str,
    nonce: &str,
    expires: u64,
) -> Vec<u8> {
    let v5 = launch_signed_message_v5(
        node,
        path,
        kind,
        project,
        separate_worktree,
        identity_change,
        launch_options,
        confirmed,
        settings,
        account,
        nonce,
        expires,
    );
    // As v5 over v4: the domain is renamed and the session goes in before the nonce, which is cut off with the expiry and put back.
    let tail = format!("\0{nonce}\0{expires}");
    let head = &v5[b"directory-action-v5".len()..v5.len() - tail.len()];
    let mut out = b"directory-action-v6".to_vec();
    out.extend_from_slice(head);
    out.push(0);
    out.extend_from_slice(session.as_bytes());
    out.extend_from_slice(tail.as_bytes());
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod launch_vector_tests {
    /// The vectors the web window and the terminal client check too (one file, three implementations).
    #[test]
    fn the_shared_launch_signing_vectors_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/directory-action-v3.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let list = |x: &serde_json::Value| -> Vec<String> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        for c in v["cases"].as_array().unwrap() {
            let m = super::launch_signed_message(
                c["node"].as_str().unwrap(),
                c["path"].as_str().unwrap(),
                c["kind"].as_str().unwrap(),
                c["project"].as_str().unwrap(),
                c["separate"].as_bool().unwrap(),
                c["identity_change"].as_bool().unwrap(),
                &list(&c["options"]),
                &list(&c["confirmed"]),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
            assert!(
                seen.insert(hex),
                "two cases sign the same bytes: {}",
                c["name"]
            );
        }
    }

    /// ADR-0066: the same for `directory-action-v4`, the launch with settings.
    #[test]
    fn the_shared_launch_settings_signing_vectors_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/directory-action-v4.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let list = |x: &serde_json::Value| -> Vec<String> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        };
        let pairs = |x: &serde_json::Value| -> Vec<(String, String)> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        p[0].as_str().unwrap().to_string(),
                        p[1].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        for c in v["cases"].as_array().unwrap() {
            let m = super::launch_signed_message_v4(
                c["node"].as_str().unwrap(),
                c["path"].as_str().unwrap(),
                c["kind"].as_str().unwrap(),
                c["project"].as_str().unwrap(),
                c["separate"].as_bool().unwrap(),
                c["identity_change"].as_bool().unwrap(),
                &list(&c["options"]),
                &list(&c["confirmed"]),
                &pairs(&c["settings"]),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
            assert!(
                seen.insert(hex),
                "two cases sign the same bytes: {}",
                c["name"]
            );
        }
    }

    /// ADR-0134 decision 4 (M3.10): the same for `directory-action-v5`, the launch that chose an account.
    #[test]
    fn the_shared_launch_account_signing_vectors_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/directory-action-v5.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let list = |x: &serde_json::Value| -> Vec<String> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        };
        let pairs = |x: &serde_json::Value| -> Vec<(String, String)> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        p[0].as_str().unwrap().to_string(),
                        p[1].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        let cases = v["cases"].as_array().unwrap();
        assert!(cases.len() >= 7);
        for c in cases {
            let m = super::launch_signed_message_v5(
                c["node"].as_str().unwrap(),
                c["path"].as_str().unwrap(),
                c["kind"].as_str().unwrap(),
                c["project"].as_str().unwrap(),
                c["separate"].as_bool().unwrap(),
                c["identity_change"].as_bool().unwrap(),
                &list(&c["options"]),
                &list(&c["confirmed"]),
                &pairs(&c["settings"]),
                c["account"].as_str().unwrap(),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
            assert!(
                seen.insert(hex),
                "two cases sign the same bytes: {}",
                c["name"]
            );
        }
    }

    /// ADR-0154: the same for `directory-action-v6`, the launch that picked an earlier session.
    #[test]
    fn the_shared_launch_session_signing_vectors_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/directory-action-v6.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let list = |x: &serde_json::Value| -> Vec<String> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        };
        let pairs = |x: &serde_json::Value| -> Vec<(String, String)> {
            x.as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        p[0].as_str().unwrap().to_string(),
                        p[1].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        let cases = v["cases"].as_array().unwrap();
        assert!(cases.len() >= 7);
        for c in cases {
            let m = super::launch_signed_message_v6(
                c["node"].as_str().unwrap(),
                c["path"].as_str().unwrap(),
                c["kind"].as_str().unwrap(),
                c["project"].as_str().unwrap(),
                c["separate"].as_bool().unwrap(),
                c["identity_change"].as_bool().unwrap(),
                &list(&c["options"]),
                &list(&c["confirmed"]),
                &pairs(&c["settings"]),
                c["account"].as_str().unwrap(),
                c["session"].as_str().unwrap(),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
            assert!(
                seen.insert(hex),
                "two cases sign the same bytes: {}",
                c["name"]
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("directory-id-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    /// A home folder with secret folders, the node's own folder (holding its worktrees) and ordinary folders; canonical paths.
    struct Home {
        home: PathBuf,
        node: PathBuf,
        worktrees: PathBuf,
    }
    fn home(name: &str) -> Home {
        let home = std::fs::canonicalize(temp(name)).unwrap();
        for d in [
            ".ssh",
            ".aws",
            ".config/gh",
            ".config/nvim",
            "code/app/.git",
            "code/notes",
            ".agora/worktrees/agent-1",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("code/readme.txt"), "a file").unwrap();
        std::fs::write(home.join("plain.txt"), "a file").unwrap();
        Home {
            node: home.join(".agora"),
            worktrees: home.join(".agora/worktrees"),
            home,
        }
    }
    fn scope(h: &Home) -> ListScope<'_> {
        ListScope {
            home: Some(&h.home),
            node_home: &h.node,
            worktree_root: &h.worktrees,
            budget: std::time::Duration::from_secs(5),
        }
    }
    fn names(e: &v1::DirectoryEntries) -> Vec<(String, bool)> {
        e.entries
            .iter()
            .map(|x| (x.name.clone(), x.is_git))
            .collect()
    }

    #[test]
    fn a_listing_has_folders_only_sorted_with_git_marked_and_secrets_hidden() {
        let h = home("list-home");
        // An empty path is the home folder: no secret folder, no node folder, no file.
        let top = list("", &scope(&h)).unwrap();
        // Answered in the plain spelling (no `\\?\\` on Windows), as `directory.inspect` answers.
        let plain = agora_platform::canonicalize_plain(&h.home).unwrap();
        assert_eq!(top.path, plain.to_string_lossy());
        assert_eq!(top.parent, plain.parent().unwrap().to_string_lossy());
        assert_eq!(
            names(&top),
            [(".config".to_string(), false), ("code".to_string(), false)]
        );
        assert!(!top.truncated);
        // One level down: only what is not secret there either; a folder holding `.git` is marked.
        let config = list(&h.home.join(".config").to_string_lossy(), &scope(&h)).unwrap();
        assert_eq!(names(&config), [("nvim".to_string(), false)]);
        let code = list(&h.home.join("code").to_string_lossy(), &scope(&h)).unwrap();
        assert_eq!(
            names(&code),
            [("app".to_string(), true), ("notes".to_string(), false)]
        );
        // A repository's `.git` is not listed (it shows as `is_git` on its folder).
        let app = list(&h.home.join("code/app").to_string_lossy(), &scope(&h)).unwrap();
        assert!(app.entries.is_empty(), "{app:?}");
        // A secret folder or the node's own is refused outright; its worktrees are fine.
        for refused in [
            h.home.join(".ssh"),
            h.home.join(".config/gh"),
            h.node.clone(),
        ] {
            let e = list(&refused.to_string_lossy(), &scope(&h)).unwrap_err();
            assert_eq!(
                format!("{:?}", e.params.get("field")),
                format!(
                    "{:?}",
                    Some(agora_protocol::ParamValue::from("directory.protected"))
                ),
                "{refused:?}"
            );
        }
        assert_eq!(
            names(&list(&h.worktrees.to_string_lossy(), &scope(&h)).unwrap()),
            [("agent-1".to_string(), false)]
        );
        // A relative path, a file and a missing folder are refused.
        for bad in [
            "code",
            &*h.home.join("plain.txt").to_string_lossy(),
            &*h.home.join("missing").to_string_lossy(),
        ] {
            assert!(list(bad, &scope(&h)).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&h.home);
    }

    #[test]
    fn a_big_folder_answers_500_and_says_there_are_more() {
        let h = home("list-big");
        let big = h.home.join("big");
        for i in 0..520 {
            std::fs::create_dir_all(big.join(format!("d{i:03}"))).unwrap();
        }
        let e = list(&big.to_string_lossy(), &scope(&h)).unwrap();
        assert_eq!(e.entries.len(), MAX_LISTED);
        assert!(e.truncated);
        let mut sorted = names(&e);
        sorted.sort();
        assert_eq!(names(&e), sorted);
        let _ = std::fs::remove_dir_all(&h.home);
    }

    #[test]
    fn a_big_folder_answers_its_first_500_by_name_not_the_first_500_it_reads() {
        // The order a folder is read in is the file system's: hashed on ext4, case-insensitive on NTFS (`a…` before `B…`). The
        // listing sorts by name (`B…` before `a…`), so the 500 it answers are the first 500 of that order, whatever came first.
        let h = home("list-order");
        let big = h.home.join("big");
        let mut all: Vec<String> = (0..500).map(|i| format!("a{i:03}")).collect();
        all.extend((0..20).map(|i| format!("B{i:03}")));
        for name in &all {
            std::fs::create_dir_all(big.join(name)).unwrap();
        }
        all.sort();
        let e = list(&big.to_string_lossy(), &scope(&h)).unwrap();
        let got: Vec<String> = e.entries.iter().map(|x| x.name.clone()).collect();
        let _ = std::fs::remove_dir_all(&h.home);
        assert!(e.truncated);
        assert_eq!(got, all[..MAX_LISTED]);
    }

    #[test]
    fn a_link_is_not_listed_and_a_secret_folder_never_shows_through_one_swapped_in() {
        let h = home("list-links");
        let secret = h.home.join(".ssh");
        std::fs::create_dir_all(secret.join("KEYS")).unwrap();
        let code = h.home.join("code");
        std::fs::create_dir_all(&code).unwrap();
        // A junction on Windows, which needs no privilege; a link that cannot be made fails the test (windows' patch).
        agora_platform::link_dir(&secret, &code.join("link")).expect("a folder link");
        let e = list(&code.to_string_lossy(), &scope(&h)).unwrap();
        assert!(!names(&e).iter().any(|(n, _)| n == "link"), "{e:?}");
        // Asked for directly, the link resolves to the secret folder and is refused.
        assert!(list(&code.join("link").to_string_lossy(), &scope(&h)).is_err());
        // `d` flips between a folder of its own and a link to `.ssh`: whichever moment the listing hits, `.ssh` is never listed,
        // whether the link is there when the path is checked (refused as secret) or swapped in after it (the open handle is not
        // the folder that was checked). The link is made once and the flip is renames only.
        let (name, link, spare) = (code.join("d"), code.join("d.link"), code.join("d.spare"));
        std::fs::create_dir_all(name.join("mine")).unwrap();
        agora_platform::link_dir(&secret, &link).expect("a folder link");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flipper = {
            let (stop, name, link, spare) =
                (stop.clone(), name.clone(), link.clone(), spare.clone());
            std::thread::spawn(move || {
                let mut flips = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = std::fs::rename(&name, &spare);
                    if std::fs::rename(&link, &name).is_ok() {
                        flips += 1;
                    }
                    let _ = std::fs::rename(&name, &link);
                    let _ = std::fs::rename(&spare, &name);
                }
                flips
            })
        };
        let target = code.join("d").to_string_lossy().into_owned();
        let (mut leaked, mut own) = (0, 0);
        for _ in 0..3000 {
            match list(&target, &scope(&h)) {
                Ok(e) if names(&e).iter().any(|(n, _)| n == "KEYS") => leaked += 1,
                Ok(_) => own += 1,
                Err(_) => {}
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let flips = flipper.join().unwrap();
        let _ = std::fs::remove_dir_all(&h.home);
        assert!(flips > 0, "the folder was never swapped for the link");
        assert_eq!(
            leaked, 0,
            "a listing showed a secret folder through a swapped link"
        );
        assert!(own > 0, "the folder of its own was never listed");
    }

    #[test]
    fn portable_identity_is_opt_in_shared_across_nodes_and_existing_metadata_is_never_overwritten()
    {
        let a = temp("a");
        let b = temp("b");
        let first = inspect(a.to_str().unwrap(), "node-a", false).unwrap();
        assert!(!a.join(METADATA).exists());
        assert!(first.0.git_root.is_empty());
        assert!(first.1.root_commit().is_empty());
        let created = inspect(a.to_str().unwrap(), "node-a", true).unwrap();
        let original = std::fs::read(a.join(METADATA)).unwrap();
        std::fs::copy(a.join(METADATA), b.join(METADATA)).unwrap();
        let clone = inspect(b.to_str().unwrap(), "node-b", false).unwrap();
        assert_eq!(created.0.project_id, clone.0.project_id);
        assert!(created.0.portable);
        inspect(a.to_str().unwrap(), "node-a", true).unwrap();
        assert_eq!(std::fs::read(a.join(METADATA)).unwrap(), original);
        let _ = std::fs::remove_dir_all(a);
        let _ = std::fs::remove_dir_all(b);
    }

    /// ADR-0052 Amendment A (option A, t-940): a checkout the node works from takes its `.agent-project.json` id, the one
    /// `inspect` answers for the same folder, so a node's own project and a folder chosen in the window are one project; without the
    /// file, or with one that is not a regular file, it keeps the checkout's id.
    #[test]
    fn a_checkout_takes_the_id_of_its_project_file_as_the_window_does() {
        let repo = temp("checkout-project");
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let checkout = crate::git::discover_checkout(&repo).unwrap();
        assert_eq!(checkout_project(&checkout), checkout.project);
        let (info, _) = inspect(repo.to_str().unwrap(), "n", true).unwrap();
        assert!(info.portable);
        assert_eq!(checkout_project(&checkout).to_string(), info.project_id);
        assert_ne!(checkout_project(&checkout), checkout.project);
        // A file that is not one (a folder in its place) keeps the checkout's id.
        std::fs::remove_file(repo.join(METADATA)).unwrap();
        std::fs::create_dir(repo.join(METADATA)).unwrap();
        assert_eq!(checkout_project(&checkout), checkout.project);
        let _ = std::fs::remove_dir_all(repo);
    }

    /// #1150 (review of #1234, F1): what a node stopped while placing the identity file left beside it (a second name of the file,
    /// where it was linked into place) is removed by the next look at the folder: only names of that exact form, only regular files,
    /// only once a minute old (a placing under way keeps its file), never a link; the identity file itself is untouched.
    #[test]
    fn a_leftover_of_placing_the_identity_file_is_removed_by_the_next_look() {
        let folder = temp("leftover");
        inspect(folder.to_str().unwrap(), "node-a", true).unwrap();
        let meta = folder.join(METADATA);
        let original = std::fs::read(&meta).unwrap();
        let name = |hex: &str| folder.join(format!("{METADATA}.{hex}.tmp"));
        let hex = |c: char| c.to_string().repeat(32);
        let age = |p: &Path, secs: u64| {
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        // A second name of the identity file, an hour old: removed, the file keeps its id.
        let second = name(&hex('a'));
        std::fs::hard_link(&meta, &second).unwrap();
        age(&second, 3600);
        // One being placed right now: kept.
        let fresh = name(&hex('b'));
        std::fs::write(&fresh, b"{}").unwrap();
        // Not of that form (uppercase hex, short, another file's name): kept, however old.
        let others = [
            name(&hex('C')),
            name("abc"),
            folder.join(format!("{METADATA}.tmp")),
            folder.join(format!("notes.{}.tmp", hex('d'))),
        ];
        for o in &others {
            std::fs::write(o, b"x").unwrap();
            age(o, 3600);
        }
        // A link of that form, to a file elsewhere: kept, and so is what it points at.
        let target = folder.join("elsewhere");
        std::fs::write(&target, b"keep").unwrap();
        age(&target, 3600);
        let link = name(&hex('e'));
        let linked = agora_platform::symlink(&target, &link).is_ok();
        let again = inspect(folder.to_str().unwrap(), "node-a", false).unwrap();
        assert!(again.0.portable);
        assert!(!second.exists(), "the old second name is removed");
        assert_eq!(std::fs::read(&meta).unwrap(), original);
        assert!(fresh.exists(), "a placing under way keeps its file");
        for o in &others {
            assert!(o.exists(), "{}", o.display());
        }
        if linked {
            assert!(
                std::fs::symlink_metadata(&link).is_ok(),
                "a link is never removed"
            );
        }
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// #1150 (follow-up of #1231): a new identity file is placed whole. It was created empty and then written, so a node killed in
    /// between left an empty file that refused the folder until someone removed it, and anything reading meanwhile saw it empty. A
    /// reader watching the folder while identities are created never sees the file without its id.
    #[test]
    fn a_new_identity_file_is_never_seen_without_its_id() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let root = temp("placed");
        let (mut partial, mut seen) = (0, 0);
        for i in 0..40 {
            let folder = root.join(format!("f{i}"));
            std::fs::create_dir_all(&folder).unwrap();
            let meta = folder.join(METADATA);
            let done = Arc::new(AtomicBool::new(false));
            let watcher = {
                let (meta, done) = (meta.clone(), Arc::clone(&done));
                std::thread::spawn(move || {
                    let (mut partial, mut seen) = (0, 0);
                    while !done.load(Ordering::Relaxed) {
                        if let Ok(bytes) = std::fs::read(&meta) {
                            seen += 1;
                            if serde_json::from_slice::<serde_json::Value>(&bytes).is_err() {
                                partial += 1;
                            }
                        }
                    }
                    (partial, seen)
                })
            };
            let made = inspect(folder.to_str().unwrap(), "node-a", true);
            done.store(true, Ordering::Relaxed);
            let (p, s) = watcher.join().unwrap();
            assert!(made.unwrap().0.portable);
            (partial, seen) = (partial + p, seen + s);
            // Nothing is left beside it.
            let names: Vec<String> = std::fs::read_dir(&folder)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, [METADATA]);
        }
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(partial, 0, "seen without its id {partial} of {seen} times");
    }
    #[test]
    fn a_selected_folder_is_reported_in_the_spelling_programs_can_start_in() {
        // On Windows `canonicalize` answers `\\?\C:\...`, and `cmd.exe` started there runs in `C:\Windows` instead.
        let a = temp("plain");
        let (info, _) = inspect(a.to_str().unwrap(), "node-a", false).unwrap();
        assert!(!info.path.starts_with(r"\\?\"), "{}", info.path);
        let _ = std::fs::remove_dir_all(a);
    }
    /// F980: a folder whose real path is not UTF-8 (`a\xff`, reached through a UTF-8 link) would be answered and identified as
    /// `a\u{FFFD}`, another folder, and a launch for it would start there. It is refused; the literal `a\u{FFFD}` folder still works.
    #[cfg(unix)]
    #[test]
    fn a_folder_whose_path_is_not_utf8_is_refused_never_answered_as_another_folder() {
        use std::os::unix::ffi::OsStrExt;
        let base = std::fs::canonicalize(temp("lossy")).unwrap();
        let raw = base.join(std::ffi::OsStr::from_bytes(b"a\xff"));
        let literal = base.join("a\u{FFFD}");
        // A file system that refuses names that are not UTF-8 (APFS) cannot hold such a folder at all.
        if std::fs::create_dir_all(raw.join("sub")).is_err() {
            let _ = std::fs::remove_dir_all(base);
            return;
        }
        std::fs::create_dir_all(&literal).unwrap();
        std::os::unix::fs::symlink(&raw, base.join("link")).unwrap();
        std::os::unix::fs::symlink(raw.join("sub"), base.join("link-sub")).unwrap();
        for refused in ["link", "link-sub"] {
            let e = inspect(base.join(refused).to_str().unwrap(), "n", false).unwrap_err();
            assert_eq!(
                format!("{:?}", e.params.get("field")),
                format!(
                    "{:?}",
                    Some(agora_protocol::ParamValue::from("directory.path"))
                ),
                "{refused}"
            );
        }
        let (info, _) = inspect(literal.to_str().unwrap(), "n", false).unwrap();
        assert_eq!(info.path, literal.to_str().unwrap());
        let _ = std::fs::remove_dir_all(base);
    }

    /// F981: whoever works in the folder can swap the checked `.agent-project.json` for a link (to a file elsewhere, `/dev/zero`, a
    /// FIFO) before it is read. The link's target is a small, valid, regular file, so only opening the name as itself (never
    /// following a link) refuses it: whichever moment the swap hits, the answer never comes from the link.
    #[cfg(unix)]
    #[test]
    fn project_metadata_swapped_for_a_link_after_its_check_is_never_read() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        const GOOD: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        const BAD: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let base = std::fs::canonicalize(temp("metadata-swap")).unwrap();
        let folder = base.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        let meta = folder.join(METADATA);
        let elsewhere = base.join("elsewhere.json");
        std::fs::write(&elsewhere, format!(r#"{{"project_id":"{BAD}"}}"#)).unwrap();
        let good = format!(r#"{{"project_id":"{GOOD}"}}"#);
        // The fixture is read as the folder's own metadata before any swap. A temporary folder inside a Git checkout is identified
        // by that checkout's root instead, and the swap would test nothing there: skipped.
        std::fs::write(&meta, &good).unwrap();
        let path = folder.to_str().unwrap().to_string();
        let (first, _) = inspect(&path, "n", false).unwrap();
        if first.project_id != format!("id:{GOOD}") {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flips = std::sync::Arc::new(AtomicU64::new(0));
        let flipper = {
            let (stop, flips, meta, elsewhere, good, folder) = (
                stop.clone(),
                flips.clone(),
                meta.clone(),
                elsewhere.clone(),
                good.clone(),
                folder.clone(),
            );
            std::thread::spawn(move || {
                let (tmp_file, tmp_link) = (folder.join("tmp-file"), folder.join("tmp-link"));
                while !stop.load(Ordering::Relaxed) {
                    let _ = std::fs::write(&tmp_file, &good);
                    let _ = std::fs::rename(&tmp_file, &meta);
                    let _ = std::fs::remove_file(&tmp_link);
                    let _ = std::os::unix::fs::symlink(&elsewhere, &tmp_link);
                    if std::fs::rename(&tmp_link, &meta).is_ok() {
                        flips.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
        };
        let (mut leaked, mut own) = (0, 0);
        // At least 1000 looks, and on until the link has been swapped in some times (bounded, for a machine that never runs the
        // swapping thread).
        for n in 0..200_000 {
            if n >= 1000 && flips.load(Ordering::Relaxed) >= 100 {
                break;
            }
            match inspect(&path, "n", false) {
                Ok((i, _)) if i.project_id == format!("id:{BAD}") => leaked += 1,
                Ok(_) => own += 1,
                Err(_) => {}
            }
        }
        stop.store(true, Ordering::Relaxed);
        flipper.join().unwrap();
        let flips = flips.load(Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&base);
        assert!(flips > 0, "the file was never swapped for the link");
        // How often the file of its own wins the race depends on the machine; only an answer from the link is a failure.
        assert_eq!(
            leaked, 0,
            "an answer came from a link swapped in (own file read {own} times)"
        );
    }

    #[test]
    fn an_existing_binding_never_silently_changes_identity_and_corrupt_state_fails_closed() {
        let p = temp("binding");
        let file = p.join("bindings.json");
        let mut b = Bindings::load(file.clone());
        let info = v1::DirectoryInfo {
            path: "/work".into(),
            project_id: "first".into(),
            ..Default::default()
        };
        b.confirm(&info).unwrap();
        let changed = v1::DirectoryInfo {
            project_id: "second".into(),
            ..info.clone()
        };
        assert_eq!(Bindings::load(file.clone()).previous(&changed), "first");
        std::fs::write(&file, b"invalid").unwrap();
        assert!(Bindings::load(file).confirm(&changed).is_err());
        let _ = std::fs::remove_dir_all(p);
    }

    /// t-13471: with no room for open files, or for just a few, a folder's identity is the right one or not known, never another: a
    /// checkout is not taken for a plain folder, nor one with an `origin` for one without, nor one with an identity file for one
    /// without. The limit is a whole process's, so the test runs itself again under a small one.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_looked_at_for_want_of_open_files_gets_no_other_identity() {
        const ALONE: &str = "AGORA_TEST_FEW_FILES";
        if std::env::var_os(ALONE).is_none() {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", "ulimit -n 64 && exec \"$0\" \"$@\""])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "--nocapture", "--test-threads=1"])
                .arg("directory::tests::a_folder_that_cannot_be_looked_at_for_want_of_open_files_gets_no_other_identity")
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.contains("looked with every room"),
                "{said}{}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
        let dir = temp("few-files");
        let (remote, portable) = (dir.join("remote"), dir.join("portable"));
        for repo in [&remote, &portable] {
            std::fs::create_dir_all(repo).unwrap();
            for args in [
                &["init", "-q", "-b", "main"][..],
                &["commit", "-q", "--allow-empty", "-m", "init"][..],
                &["remote", "add", "origin", "https://example.com/a/b.git"][..],
            ] {
                assert!(std::process::Command::new("git")
                    .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-C"])
                    .arg(repo)
                    .args(args)
                    .status()
                    .unwrap()
                    .success());
            }
        }
        std::fs::write(
            portable.join(METADATA),
            r#"{"project_id":"11111111-1111-4111-8111-111111111111"}"#,
        )
        .unwrap();
        for repo in [&remote, &portable] {
            let path = repo.to_str().unwrap();
            let right = inspect(path, "n", false).unwrap().0.project_id;
            let (mut refused, mut known) = (0, 0);
            for room in 0..40 {
                let mut held = Vec::new();
                while let Ok(f) = std::fs::File::open("/dev/null") {
                    held.push(f);
                }
                held.truncate(held.len() - room);
                let asked = inspect(path, "n", false);
                let start = crate::supervisor::start_checkout(repo);
                drop(held);
                match asked {
                    Ok((info, _)) => {
                        assert_eq!(info.project_id, right, "room for {room}");
                        known += 1;
                    }
                    Err(e) => {
                        assert_eq!(e.code, ErrorCode::NodeResourceLimit, "room for {room}: {e}");
                        refused += 1;
                    }
                }
                match start {
                    Ok(c) => assert_eq!(c.project.to_string(), right, "room for {room}"),
                    Err(e) => {
                        assert!(
                            matches!(e, crate::git::GitError::NoRoom { files: true }),
                            "room for {room}: {e:?}"
                        );
                    }
                }
            }
            assert!(refused > 0 && known > 0, "{refused} refused, {known} known");
        }
        println!("looked with every room");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// t-13332: a start on a full disk was refused as a request that was not valid; it names the disk now, and only then.
    #[test]
    fn a_confirmation_the_disk_has_no_room_for_names_the_disk() {
        let e = not_kept(&std::io::ErrorKind::StorageFull.into());
        assert_eq!(e.code, ErrorCode::NodeResourceLimit);
        assert_eq!(e.params.get("resource"), Some(&"disk".into()));
        let e = not_kept(&std::io::ErrorKind::PermissionDenied.into());
        assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
    }

    /// ADR-0115: a folder confirmed while this node kept the case of a GitHub remote's path is the same project once it folds it: no
    /// "identity changed", and the next confirmation writes the folded id. Any other change is still one; another host keeps its case.
    #[test]
    fn a_binding_that_differs_only_by_the_case_fold_is_the_same_project() {
        let p = temp("binding-case");
        let file = p.join("bindings.json");
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (cased, folded) = (
            format!("github.com/Example/Project#{root}"),
            format!("github.com/example/project#{root}"),
        );
        let other_host = format!("git.example.org/O/R#{root}");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            &file,
            serde_json::to_vec(&serde_json::json!({"/work": cased, "/self-hosted": other_host}))
                .unwrap(),
        )
        .unwrap();
        let info = |path: &str, id: &str| v1::DirectoryInfo {
            path: path.into(),
            project_id: id.into(),
            ..Default::default()
        };
        let mut b = Bindings::load(file.clone());
        assert_eq!(b.previous(&info("/work", &folded)), "");
        assert_eq!(b.previous(&info("/work", &cased)), "");
        // Another repository, or the same name with another root, is still a change.
        assert_eq!(
            b.previous(&info(
                "/work",
                &format!("github.com/example/project2#{root}")
            )),
            folded
        );
        assert_eq!(
            b.previous(&info(
                "/work",
                &format!("github.com/example/project#{}", "f".repeat(40))
            )),
            folded
        );
        assert_eq!(
            b.previous(&info(
                "/self-hosted",
                &format!("git.example.org/o/r#{root}")
            )),
            other_host
        );
        b.confirm(&info("/work", &folded)).unwrap();
        let written: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(written["/work"], folded);
        assert_eq!(written["/self-hosted"], other_host);
        let _ = std::fs::remove_dir_all(p);
    }

    /// ADR-0189 decision 5: a folder confirmed under a moved repository's old id is the same project under the new one: no "identity
    /// changed", and the next confirmation writes the new id. Another root, or another repository of either owner, is still a change.
    #[test]
    fn a_binding_made_under_a_moved_repositorys_old_id_is_the_same_project() {
        let p = temp("binding-moved");
        let file = p.join("bindings.json");
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            &file,
            serde_json::to_vec(&serde_json::json!({ "/work": old })).unwrap(),
        )
        .unwrap();
        let info = |id: &str| v1::DirectoryInfo {
            path: "/work".into(),
            project_id: id.into(),
            ..Default::default()
        };
        let mut b = Bindings::load(file.clone());
        assert_eq!(b.previous(&info(&new)), "");
        for other in [
            format!("github.com/agorawing/agora#{}", "f".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
            format!("github.com/ersinkoc/agora2#{root}"),
        ] {
            assert_eq!(b.previous(&info(&other)), new, "{other}");
        }
        b.confirm(&info(&new)).unwrap();
        let written: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(written["/work"], new);
        let _ = std::fs::remove_dir_all(p);
    }

    /// ADR-0064 decision 3: `workspaces-clean-v1`, against the shared vectors (written from the spec, not from this code).
    #[test]
    fn the_shared_workspaces_clean_signing_vectors_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/workspaces-clean-v1.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut seen = std::collections::HashSet::new();
        for c in v["cases"].as_array().unwrap() {
            let paths: Vec<String> = c["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect();
            let m = super::workspaces_clean_signed_message(
                c["node"].as_str().unwrap(),
                &paths,
                c["build_output_only"].as_bool().unwrap(),
                c["dry_run"].as_bool().unwrap(),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
            assert!(
                seen.insert(hex),
                "two cases sign the same bytes: {}",
                c["name"]
            );
        }
    }

    #[test]
    fn f425_list_duration_max_no_panic() {
        let dir = std::env::temp_dir().join(format!("agora-f425-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let home = std::env::temp_dir();
        let node_home = dir.join("node");
        let wt_root = dir.join("wt");
        let scope = ListScope {
            home: Some(&home),
            node_home: &node_home,
            worktree_root: &wt_root,
            budget: std::time::Duration::MAX,
        };
        let res = list(&dir.to_string_lossy(), &scope).unwrap();
        assert!(res.entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
