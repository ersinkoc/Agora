//! Project identity: optional portable UUID (ADR-0052), Git discovery (ADR-0003), or node-local folder.

use std::{fmt, net::Ipv6Addr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    /// Root commit is not 40 (SHA-1) or 64 (SHA-256) hex digits.
    InvalidRootCommit,
    /// The remote URL could not be understood.
    InvalidRemote,
}

/// Logical project identity; Git discovery and portable UUIDs are independent of machine.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectId {
    remote: Option<String>,
    root_commit: String,
    explicit: Option<String>,
}

impl ProjectId {
    pub fn new(remote_url: Option<&str>, root_commit: &str) -> Result<Self, ProjectError> {
        let root = root_commit.trim().to_ascii_lowercase();
        if !matches!(root.len(), 40 | 64) || !root.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ProjectError::InvalidRootCommit);
        }
        let remote = remote_url.map(normalize_remote).transpose()?;
        Ok(Self {
            remote,
            root_commit: root,
            explicit: None,
        })
    }

    /// A portable logical project id, independent of a Git repository's detected identity.
    pub fn portable(id: &str) -> Result<Self, ProjectError> {
        let valid = id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| {
                if [8, 13, 18, 23].contains(&i) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            });
        if !valid {
            return Err(ProjectError::InvalidRemote);
        }
        Ok(Self {
            remote: None,
            root_commit: String::new(),
            explicit: Some(format!("id:{}", id.to_ascii_lowercase())),
        })
    }

    /// A node-local folder identity. This has no Git root commit or inferred remote.
    pub fn directory(node: &str, path: &str) -> Self {
        Self {
            remote: None,
            root_commit: String::new(),
            explicit: Some(format!("folder:{node}:{path}")),
        }
    }

    /// Whether a written identity is a plain folder's ([`ProjectId::directory`]).
    pub fn is_directory(written: &str) -> bool {
        written.starts_with("folder:")
    }

    pub fn remote(&self) -> Option<&str> {
        self.remote.as_deref()
    }

    /// Empty for a logical project or a non-Git folder; these do not have a Git root commit.
    pub fn root_commit(&self) -> &str {
        &self.root_commit
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(id) = &self.explicit {
            return f.write_str(id);
        }
        match &self.remote {
            Some(r) => write!(f, "{r}#{}", self.root_commit),
            None => write!(f, "#{}", self.root_commit),
        }
    }
}

/// Normalize a git remote to `host/owner/repo`: scheme, user info, port, query, fragment, a trailing `.git`, and trailing
/// slashes are dropped; the host is lowercased. The path keeps its case, since a self-hosted server may tell
/// `Owner/Repo` from `owner/repo`, except on the hosts in [`CASE_INSENSITIVE_HOSTS`], which do not: there the
/// path is lowercased and a trailing `.git` is dropped whatever its case. A repository in [`KNOWN_MOVES`] is named where it lives
/// now (ADR-0189): this is the project's identity. To talk to the host, use [`normalize_remote_address`].
/// Handles `https://`, `http://`, `ssh://`, `git://`, and scp-like `user@host:path` forms.
pub fn normalize_remote(url: &str) -> Result<String, ProjectError> {
    let address = normalize_remote_address(url)?;
    // ADR-0189: a repository that moved is named where it lives now. The host has no `/` (an IPv6 host is bracketed).
    Ok(
        match address
            .split_once('/')
            .and_then(|(host, path)| moved_to(host, path))
        {
            Some(now) => now.to_string(),
            None => address,
        },
    )
}

/// t-10616: [`normalize_remote`] without [`KNOWN_MOVES`]: the remote's own `host/path` (normalized and case-folded the same way). What
/// talks to the host or builds a link to it uses this: a move in the table may not have happened on the host yet, and asking for the
/// new name then finds nothing.
pub fn normalize_remote_address(url: &str) -> Result<String, ProjectError> {
    let url = url.trim();
    let (host_part, path) = if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "http" | "ssh" | "git") {
            return Err(ProjectError::InvalidRemote);
        }
        // A URI fragment is client-side metadata, never part of the repository path sent to the Git server; a query is not part of the
        // repository's name either and may carry a token (`?private_token=…`), so neither reaches the project id (G008, t-575).
        let rest = rest
            .split_once(['?', '#'])
            .map_or(rest, |(remote, _)| remote);
        let (authority, path) = rest.split_once('/').ok_or(ProjectError::InvalidRemote)?;
        (authority.to_string(), path.to_string())
    } else if let Some((prefix, suffix)) = url.split_once(':') {
        if prefix.len() == 1
            && prefix.as_bytes()[0].is_ascii_alphabetic()
            && suffix.starts_with(['/', '\\'])
        {
            return Err(ProjectError::InvalidRemote);
        }
        // scp-like: [user@]host:path, with the separator after any bracketed host.
        let (authority, path) = if prefix
            .rsplit('@')
            .next()
            .is_some_and(|h| h.starts_with('['))
        {
            let end = url.find(']').ok_or(ProjectError::InvalidRemote)? + 1;
            let (authority, path) = url.split_at(end);
            (
                authority,
                path.strip_prefix(':').ok_or(ProjectError::InvalidRemote)?,
            )
        } else {
            (prefix, suffix)
        };
        // In scp-like syntax a query is still client-side metadata that may carry a token (G008, t-575), but a `#` is a literal
        // file-name character (F416): only `?` ends the path here.
        let path = path.split_once('?').map_or(path, |(remote, _)| remote);
        if authority.contains('/') {
            return Err(ProjectError::InvalidRemote);
        }
        (authority.to_string(), path.to_string())
    } else {
        return Err(ProjectError::InvalidRemote);
    };
    if host_part
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(ProjectError::InvalidRemote);
    }
    let valid_port = |port: &str| {
        !port.is_empty()
            && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|p| p != 0)
    };
    let host_port = host_part.rsplit('@').next().unwrap_or(&host_part);
    let host = if host_port.starts_with('[') {
        let end = host_port.find(']').ok_or(ProjectError::InvalidRemote)? + 1;
        let (host, port) = host_port.split_at(end);
        let address = host[1..host.len() - 1]
            .parse::<Ipv6Addr>()
            .map_err(|_| ProjectError::InvalidRemote)?;
        if !port.is_empty() && port.strip_prefix(':').is_none_or(|port| !valid_port(port)) {
            return Err(ProjectError::InvalidRemote);
        }
        format!("[{address}]")
    } else {
        let host = match host_port.split_once(':') {
            Some((host, port)) if valid_port(port) && !host.contains(':') => host,
            Some(_) => return Err(ProjectError::InvalidRemote),
            None => host_port,
        };
        host.to_ascii_lowercase()
    };
    let path = path.trim_matches('/');
    let stripped = strip_git_suffix(&host, path);
    if stripped.is_empty() || stripped.ends_with('/') {
        return Err(ProjectError::InvalidRemote);
    }
    let path = stripped.trim_end_matches('/');
    if host.is_empty()
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
        || path.is_empty()
        || path.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(ProjectError::InvalidRemote);
    }
    let path = fold_path(&host, path);
    Ok(format!("{host}/{path}"))
}

/// ADR-0115: Git hosts that treat owner and repository names without regard to case, so a repository renamed only in case
/// answers at either spelling. Exact host names only: a subdomain (a self-hosted `gitlab.example.com`) keeps its case. It is data
/// here, never a node setting, since two nodes with different lists would split one project again; adding a host is one line and a
/// test.
pub const CASE_INSENSITIVE_HOSTS: &[&str] =
    &["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];

/// ADR-0189: repositories that moved (a transfer or a rename on their host), as normalized `host/path` pairs, old first: both clones,
/// made before and after the move, are one project under the new location's id. Whole names only (no prefix, no sub-path). It is data
/// here, never a node setting, since two nodes with different tables would split one project again; adding a move is one line and a
/// test. An entry is only safe when the old owner's namespace is controlled by the same party: a repository created later at the old name
/// with the same root commit is read as the moved one. The browser table in `fixtures/project-moves.json` is checked against this one.
pub const KNOWN_MOVES: &[(&str, &str)] =
    &[("github.com/ersinkoc/agora", "github.com/agorawing/agora")];

/// ADR-0189: where the repository at `host`/`path` (normalized, case already folded) lives now, when it moved: the end of its chain in
/// [`KNOWN_MOVES`]. `None` when it did not move. It compares the parts as they are (no allocation: the hub folds every event it reads),
/// and follows a chain at most as many steps as the table has entries, so a cycle cannot loop.
fn moved_to(host: &str, path: &str) -> Option<&'static str> {
    moved_in(KNOWN_MOVES, host, path)
}

/// ADR-0189: the ids [`KNOWN_MOVES`] moved to `id` (a folded `host/path#root`): each earlier name of the repository with the same root,
/// following a chain back (nearest first). A value stored under one of them before the move is read under `id` by trying these after
/// `id` itself (fold on read: nothing is rewritten, so a downgrade still finds it). Empty for an id that nothing moved to.
pub fn former_ids(id: &str) -> Vec<String> {
    former_in(KNOWN_MOVES, id)
}

/// [`former_ids`] in `table` (a test gives its own).
fn former_in(table: &[(&'static str, &'static str)], id: &str) -> Vec<String> {
    let Some((name, root)) = id.rsplit_once('#') else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    let mut names = vec![name.to_string()];
    while let Some(now) = names.pop() {
        for (old, _) in table.iter().filter(|(_, new)| *new == now) {
            let former = format!("{old}#{root}");
            if out.len() < table.len() && former != id && !out.contains(&former) {
                out.push(former);
                names.push((*old).to_string());
            }
        }
    }
    out
}

/// [`moved_to`] in `table` (a test gives its own).
fn moved_in(
    table: &[(&'static str, &'static str)],
    host: &str,
    path: &str,
) -> Option<&'static str> {
    let (_, mut now) = table
        .iter()
        .find(|(old, _)| old.split_once('/') == Some((host, path)))?;
    for _ in 0..table.len() {
        match table.iter().find(|(old, _)| *old == now) {
            Some((_, next)) => now = next,
            None => break,
        }
    }
    Some(now)
}

/// Drop one trailing `.git`: case-insensitively on [`CASE_INSENSITIVE_HOSTS`] hosts, exactly as before elsewhere. This runs
/// once, before [`fold_path`], so a repository literally named `repo.git` keeps that name after its `.git` suffix is removed.
fn strip_git_suffix<'a>(host: &str, path: &'a str) -> &'a str {
    if !CASE_INSENSITIVE_HOSTS.contains(&host) {
        return path.strip_suffix(".git").unwrap_or(path);
    }
    let Some(start) = path.len().checked_sub(4) else {
        return path;
    };
    path.get(start..)
        .filter(|suffix| suffix.eq_ignore_ascii_case(".git"))
        .map_or(path, |_| &path[..start])
}

/// ADR-0115: a remote's path as its project id spells it: lowercased on a [`CASE_INSENSITIVE_HOSTS`] host (`host` already
/// lowercase), unchanged on any other.
fn fold_path<'a>(host: &str, path: &'a str) -> std::borrow::Cow<'a, str> {
    if CASE_INSENSITIVE_HOSTS.contains(&host) && path.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(path.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(path)
    }
}

/// ADR-0115: a project id as text (`host/path#root`, as [`ProjectId`] prints it) with its path folded as [`normalize_remote`] now
/// folds it, so an id an older node made (`github.com/Owner/Repo#…`) names the same project as a newer node's. Any other id (a
/// portable `id:…`, a `folder:…`, a `#root` without a remote, another host) comes back unchanged and borrowed.
pub fn fold_project_id(id: &str) -> std::borrow::Cow<'_, str> {
    fold_in(KNOWN_MOVES, id)
}

/// [`fold_project_id`] with `table` as the known moves (a test gives its own).
fn fold_in<'a>(table: &[(&'static str, &'static str)], id: &'a str) -> std::borrow::Cow<'a, str> {
    let Some((remote, root)) = id.rsplit_once('#') else {
        return std::borrow::Cow::Borrowed(id);
    };
    let Some((host, path)) = remote.split_once('/') else {
        return std::borrow::Cow::Borrowed(id);
    };
    let folded = fold_path(host, path);
    let normalized = if CASE_INSENSITIVE_HOSTS.contains(&host) {
        strip_git_suffix(host, &folded)
    } else {
        &folded
    };
    // ADR-0189: and named where it lives now, when it moved.
    match moved_in(table, host, normalized) {
        Some(now) => std::borrow::Cow::Owned(format!("{now}#{root}")),
        None if normalized == path && matches!(&folded, std::borrow::Cow::Borrowed(_)) => {
            std::borrow::Cow::Borrowed(id)
        }
        None => std::borrow::Cow::Owned(format!("{host}/{normalized}#{root}")),
    }
}

/// ADR-0115: whether two project ids name one project once both are folded ([`fold_project_id`]).
pub fn same_project(a: &str, b: &str) -> bool {
    same_in(KNOWN_MOVES, a, b)
}

/// [`same_project`] with `table` as the known moves (a test gives its own).
fn same_in(table: &[(&'static str, &'static str)], a: &str, b: &str) -> bool {
    a == b || fold_in(table, a) == fold_in(table, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn the_browser_and_core_have_the_same_repository_moves() -> Result<(), serde_json::Error> {
        use std::collections::BTreeMap;

        let browser: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../../fixtures/project-moves.json"))?;
        let core: BTreeMap<_, _> = KNOWN_MOVES
            .iter()
            .map(|&(old, new)| (old.to_owned(), new.to_owned()))
            .collect();
        assert_eq!(browser, core);
        assert_eq!(core.len(), KNOWN_MOVES.len());
        Ok(())
    }

    #[test]
    fn all_variants_normalize_the_same() {
        // ADR-0115: GitHub's paths are folded too; the scheme, user, port and `.git` were always dropped.
        let want = "github.com/owner/repo";
        for u in [
            "git@github.com:Owner/Repo.git",
            "https://github.com/Owner/Repo.git",
            "https://github.com/Owner/Repo",
            "https://github.com/Owner/Repo/",
            "https://user:token@GitHub.com/Owner/Repo.git",
            "https://github.com/Owner/Repo.GIT",
            "git@github.com:Owner/Repo.GIT",
            "ssh://git@github.com/Owner/Repo.git",
            "ssh://git@github.com:22/Owner/Repo.git",
            "git://github.com/Owner/Repo.git",
            "http://github.com:8080/Owner/Repo",
        ] {
            assert_eq!(normalize_remote(u).as_deref(), Ok(want), "{u}");
        }
    }

    /// G008 (t-575): a remote's query is dropped like its user info and fragment, so a token passed there (`?private_token=…`, which
    /// git accepts over HTTP) never becomes part of the project id that travels to the hub. Before, the id was
    /// `gitlab.example.com/o/r.git?private_token=glpat-SECRET`.
    #[test]
    fn a_remotes_query_never_reaches_the_project_id() {
        for url in [
            "https://gitlab.example.com/o/r.git?private_token=glpat-SECRET",
            "https://gitlab.example.com/o/r?private_token=glpat-SECRET#frag",
            "git@gitlab.example.com:o/r.git?private_token=glpat-SECRET",
            "git@gitlab.example.com:o/r?private_token=glpat-SECRET#frag",
            "https://oauth2:glpat-SECRET@gitlab.example.com/o/r.git?x=1",
            "http://gitlab.example.com/o/r/?a=b&token=glpat-SECRET",
        ] {
            assert_eq!(
                normalize_remote(url).as_deref(),
                Ok("gitlab.example.com/o/r"),
                "{url}"
            );
        }
        // A remote that is all query is no remote.
        assert!(normalize_remote("https://gitlab.example.com/?o/r").is_err());
        assert!(normalize_remote("git@gitlab.example.com:?o/r").is_err());
    }

    #[test]
    fn only_the_outer_git_suffix_is_dropped() {
        assert_eq!(
            normalize_remote("https://github.com/Owner/Repo.git.git").as_deref(),
            Ok("github.com/owner/repo.git")
        );
        assert_eq!(
            normalize_remote("https://git.example.com/Owner/Repo.git.git").as_deref(),
            Ok("git.example.com/Owner/Repo.git")
        );
    }

    #[test]
    fn nested_paths_are_kept() {
        assert_eq!(
            normalize_remote("git@gitlab.com:group/sub/repo.git").as_deref(),
            Ok("gitlab.com/group/sub/repo")
        );
    }

    #[test]
    fn a_case_insensitive_hosts_path_is_one_project_whatever_its_case() {
        // ADR-0115: the field report's two clones, and every remote form of them.
        for (a, b) in [
            ("https://github.com/O/R", "git@github.com:o/r.git"),
            ("https://github.com/O/R", "https://github.com/o/r"),
            (
                "ssh://git@GitHub.com/Example/Project.git",
                "https://github.com/example/project",
            ),
            (
                "https://gitlab.com/Group/Sub/Repo.git",
                "git@gitlab.com:group/sub/repo.git",
            ),
            (
                "https://bitbucket.org/Team/Repo",
                "git@bitbucket.org:team/repo.git",
            ),
            (
                "https://codeberg.org/Forge/Repo",
                "ssh://git@codeberg.org/forge/repo.git",
            ),
            (
                "https://github.com/Owner/Repo.GIT",
                "https://github.com/owner/repo",
            ),
            (
                "git@gitlab.com:Group/Sub/Repo.GIT",
                "git@gitlab.com:group/sub/repo.git",
            ),
        ] {
            assert_eq!(normalize_remote(a), normalize_remote(b), "{a} vs {b}");
            let (pa, pb) = (
                ProjectId::new(Some(a), ROOT).unwrap_or_else(|_| unreachable!()),
                ProjectId::new(Some(b), ROOT).unwrap_or_else(|_| unreachable!()),
            );
            assert_eq!(pa, pb, "{a} vs {b}");
            assert_eq!(pa.to_string(), pa.to_string().to_ascii_lowercase());
        }
        assert_eq!(
            normalize_remote("git@gitlab.com:Group/Sub/Repo.git").as_deref(),
            Ok("gitlab.com/group/sub/repo")
        );
    }

    #[test]
    fn any_other_host_keeps_the_case_of_its_path() {
        // A self-hosted server may tell `O/R` from `o/r`: two projects, as before ADR-0115. A subdomain of a listed host is
        // another host.
        for (a, b) in [
            ("ssh://git@myhost/O/R", "ssh://git@myhost/o/r"),
            (
                "https://gitlab.example.com/O/R",
                "https://gitlab.example.com/o/r",
            ),
            ("https://gist.github.com/O/R", "https://gist.github.com/o/r"),
            (
                "git@github.example.org:O/R.git",
                "git@github.example.org:o/r.git",
            ),
            (
                "https://gist.github.com/O/R.GIT",
                "https://gist.github.com/o/r.git",
            ),
            (
                "https://git.example.com/O/R.GIT",
                "https://git.example.com/o/r",
            ),
        ] {
            assert_ne!(normalize_remote(a), normalize_remote(b), "{a} vs {b}");
        }
        assert_eq!(
            normalize_remote("ssh://git@MyHost/O/R").as_deref(),
            Ok("myhost/O/R")
        );
    }

    #[test]
    fn an_older_nodes_id_folds_to_the_newer_nodes_id() {
        let new = ProjectId::new(Some("https://github.com/example/project"), ROOT)
            .unwrap_or_else(|_| unreachable!())
            .to_string();
        let old = format!("github.com/example/Project#{ROOT}");
        assert_eq!(fold_project_id(&old), new);
        assert!(same_project(&old, &new));
        let old_upper_suffix = format!("github.com/example/Project.GIT#{ROOT}");
        assert_eq!(fold_project_id(&old_upper_suffix), new);
        assert!(same_project(&old_upper_suffix, &new));
        // A lowercase path needs no case folding, but its old suffix still has to go.
        let suffix_only = format!("github.com/example/project.git#{ROOT}");
        assert_eq!(fold_project_id(&suffix_only), new);
        assert!(same_project(&suffix_only, &new));
        assert!(matches!(
            fold_project_id(&new),
            std::borrow::Cow::Borrowed(_)
        ));
        for kept in [
            format!("myhost/O/R#{ROOT}"),
            format!("gist.github.com/O/R#{ROOT}"),
            format!("#{ROOT}"),
            "id:0f0e0d0c-0b0a-4908-8706-050403020100".to_string(),
            "folder:mac:/Users/Me/Repo".to_string(),
            "folder:mac:/Users/Me/github.com/X#Y".to_string(),
            "github.com".to_string(),
            String::new(),
        ] {
            assert!(
                matches!(fold_project_id(&kept), std::borrow::Cow::Borrowed(_)),
                "{kept}"
            );
        }
        assert!(!same_project(
            &format!("myhost/O/R#{ROOT}"),
            &format!("myhost/o/r#{ROOT}")
        ));
        // Another repository, or the same name with another root commit, is still another project.
        assert!(!same_project(
            &old,
            &format!("github.com/example/Project2#{ROOT}")
        ));
        assert!(!same_project(
            &old,
            &format!("github.com/example/project#{}", "f".repeat(40))
        ));
    }

    /// ADR-0189: clones of this repository made before and after it moved are one project, named where it lives now, in every remote
    /// form and letter case; an older node's id folds to it. Whole names only: a neighbour, a sub-path or another host is not folded.
    #[test]
    fn a_moved_repository_is_one_project_under_its_new_name() {
        let new = format!("github.com/agorawing/agora#{ROOT}");
        for url in [
            "https://github.com/ersinkoc/Agora",
            "https://github.com/ersinkoc/Agora.git",
            "git@github.com:ersinkoc/agora.git",
            "ssh://git@GitHub.com/Ersinkoc/Agora.git",
            "https://github.com/agorawing/agora",
            "git@github.com:AgoraWing/Agora.git",
        ] {
            let id = ProjectId::new(Some(url), ROOT).unwrap_or_else(|_| unreachable!());
            assert_eq!(id.to_string(), new, "{url}");
        }
        for old in [
            format!("github.com/ersinkoc/agora#{ROOT}"),
            format!("github.com/ersinkoc/Agora#{ROOT}"),
            format!("github.com/Ersinkoc/Agora.git#{ROOT}"),
        ] {
            assert_eq!(fold_project_id(&old), new, "{old}");
            assert!(same_project(&old, &new), "{old}");
        }
        assert!(matches!(
            fold_project_id(&new),
            std::borrow::Cow::Borrowed(_)
        ));
        for url in [
            "https://github.com/ersinkoc/agora2",
            "https://github.com/agorawing/other",
            "https://git.example.com/ersinkoc/agora",
            "https://gitlab.com/ersinkoc/agora",
            "https://github.com/ersinkoc/agora/sub",
        ] {
            let id = ProjectId::new(Some(url), ROOT).unwrap_or_else(|_| unreachable!());
            assert_ne!(id.to_string(), new, "{url}");
        }
        // Another root commit is another project, moved or not.
        assert!(!same_project(
            &format!("github.com/ersinkoc/agora#{}", "f".repeat(40)),
            &new
        ));
    }

    /// ADR-0189: the earlier names of a moved repository's id, with its root, chains followed back; none for any other id.
    #[test]
    fn a_moved_repositorys_id_names_its_former_ids() {
        assert_eq!(
            former_ids(&format!("github.com/agorawing/agora#{ROOT}")),
            [format!("github.com/ersinkoc/agora#{ROOT}")]
        );
        for none in [
            format!("github.com/ersinkoc/agora#{ROOT}"),
            format!("github.com/agorawing/other#{ROOT}"),
            "id:0f0e0d0c-0b0a-4908-8706-050403020100".to_string(),
            "github.com/agorawing/agora".to_string(),
            String::new(),
        ] {
            assert!(former_ids(&none).is_empty(), "{none}");
        }
        let chain = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/e/f")];
        assert_eq!(
            former_in(&chain, "h.org/e/f#r"),
            ["h.org/c/d#r".to_string(), "h.org/a/b#r".to_string()]
        );
        let cycle = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/a/b")];
        assert!(former_in(&cycle, "h.org/a/b#r").len() <= cycle.len());
    }

    /// ADR-0189: each move is written as `normalize_remote` spells a name (lower case on these hosts, no `.git`, no slash at either end),
    /// a chain is followed to its end, and a cycle ends after as many steps as the table has entries.
    ///
    /// ADR-0189 (A): what a signed statement's project is compared with: every name along a chain is the one project, with its root;
    /// another root, or another repository, never is; a cycle still answers.
    #[test]
    fn a_statement_signed_under_any_name_of_a_moved_repository_names_it_and_no_other() {
        let chain = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/e/f")];
        for (a, b) in [
            ("h.org/a/b#r", "h.org/e/f#r"),
            ("h.org/c/d#r", "h.org/e/f#r"),
            ("h.org/a/b#r", "h.org/c/d#r"),
        ] {
            assert!(same_in(&chain, a, b) && same_in(&chain, b, a), "{a} {b}");
        }
        for (a, b) in [
            ("h.org/a/b#r", "h.org/e/f#s"),
            ("h.org/e/f#r", "h.org/a/b#s"),
            ("h.org/a/b#r", "h.org/a/bc#r"),
            ("h.org/x/y#r", "h.org/e/f#r"),
        ] {
            assert!(!same_in(&chain, a, b) && !same_in(&chain, b, a), "{a} {b}");
        }
        let cycle = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/a/b")];
        assert_eq!(
            same_in(&cycle, "h.org/a/b#r", "h.org/c/d#r"),
            same_in(&cycle, "h.org/c/d#r", "h.org/a/b#r")
        );
        assert!(!same_in(&cycle, "h.org/a/b#r", "h.org/a/b#s"));
    }

    /// t-10616: a moved repository's project id is the new name, its address stays where the remote points.
    #[test]
    fn the_moves_table_names_the_project_never_the_address() {
        for (old, new) in KNOWN_MOVES {
            let path = old
                .split_once('/')
                .map(|(_, p)| p)
                .unwrap_or_else(|| unreachable!());
            for url in [
                format!("https://{old}.git"),
                format!("git@github.com:{path}"),
            ] {
                assert_eq!(normalize_remote(&url).as_deref(), Ok(*new), "{url}");
                assert_eq!(normalize_remote_address(&url).as_deref(), Ok(*old), "{url}");
                // The project's id keeps the table.
                let root = "a".repeat(40);
                assert_eq!(
                    ProjectId::new(Some(&url), &root).map(|p| p.to_string()),
                    Ok(format!("{new}#{root}")),
                    "{url}"
                );
            }
        }
        assert_eq!(
            normalize_remote_address("https://github.com/ersinkoc/Agora.git").as_deref(),
            Ok("github.com/ersinkoc/agora")
        );
        assert_eq!(
            normalize_remote_address("ssh://git@[::1]:2222/O/R").as_deref(),
            normalize_remote("ssh://git@[::1]:2222/O/R").as_deref()
        );
    }

    #[test]
    fn the_moves_table_is_normalized_and_a_chain_ends() {
        for (old, new) in KNOWN_MOVES {
            for side in [old, new] {
                let (host, path) = side.split_once('/').unwrap_or_else(|| unreachable!());
                assert!(CASE_INSENSITIVE_HOSTS.contains(&host), "{side}");
                assert_eq!(*side, side.to_ascii_lowercase(), "{side}");
                assert!(
                    !path.ends_with(".git") && !path.starts_with('/') && !path.ends_with('/'),
                    "{side}"
                );
            }
            assert_ne!(old, new);
        }
        let chain = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/e/f")];
        assert_eq!(moved_in(&chain, "h.org", "a/b"), Some("h.org/e/f"));
        assert_eq!(moved_in(&chain, "h.org", "c/d"), Some("h.org/e/f"));
        assert_eq!(moved_in(&chain, "h.org", "e/f"), None);
        let cycle = [("h.org/a/b", "h.org/c/d"), ("h.org/c/d", "h.org/a/b")];
        assert!(moved_in(&cycle, "h.org", "a/b").is_some());
    }

    #[test]
    fn the_host_list_is_exactly_the_four_hosts() {
        assert_eq!(
            CASE_INSENSITIVE_HOSTS,
            ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"]
        );
    }

    #[test]
    fn rejects_garbage() {
        for u in [
            "",
            "repo",
            "https://github.com",
            "https://github.com/",
            "https://github.com/Owner/.GIT",
            "/local/path:x",
        ] {
            assert_eq!(normalize_remote(u), Err(ProjectError::InvalidRemote), "{u}");
        }
    }

    #[test]
    fn same_repo_different_url_forms_are_one_project() {
        let a =
            ProjectId::new(Some("git@github.com:o/r.git"), ROOT).unwrap_or_else(|_| unreachable!());
        let b = ProjectId::new(Some("https://github.com/o/r"), &ROOT.to_uppercase())
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(a, b);
        assert_eq!(a.to_string(), format!("github.com/o/r#{ROOT}"));
    }

    #[test]
    fn no_remote_uses_root_commit_only() {
        let p = ProjectId::new(None, ROOT).unwrap_or_else(|_| unreachable!());
        assert_eq!(p.remote(), None);
        assert_eq!(p.to_string(), format!("#{ROOT}"));
    }

    #[test]
    fn rejects_bad_root_commit() {
        assert_eq!(
            ProjectId::new(None, "abc"),
            Err(ProjectError::InvalidRootCommit)
        );
        assert_eq!(
            ProjectId::new(None, &"g".repeat(40)),
            Err(ProjectError::InvalidRootCommit)
        );
    }

    #[test]
    fn f416_http_url_fragments_do_not_change_project_identity() {
        // github.com folds the path's case (ADR-0115); a fragment never reaches the project id.
        assert_eq!(
            normalize_remote("https://github.com/Owner/Repo.git#readme").as_deref(),
            Ok("github.com/owner/repo")
        );
        assert_eq!(
            normalize_remote("https://myhost/Owner/Repo.git#readme").as_deref(),
            Ok("myhost/Owner/Repo")
        );
    }

    #[test]
    fn verifies_f416_remote_fragment_boundaries() {
        for (remote, expected) in [
            ("https://github.com/o/r.git#readme", "github.com/o/r"),
            ("ssh://git@github.com/o/r#", "github.com/o/r"),
            // G008 (t-575): the query goes too (it may carry a token); F416 had kept it.
            ("git://github.com/o/r?download=1#top", "github.com/o/r"),
            ("git@github.com:o/r#literal", "github.com/o/r#literal"),
        ] {
            assert_eq!(
                normalize_remote(remote).as_deref(),
                Ok(expected),
                "{remote}"
            );
        }
        println!("FIX VERIFIED");
    }

    #[test]
    fn portable_ids_require_the_full_length_and_all_separators() {
        let v = "0F8FAD5B-D9CB-469F-A165-70867728950E";
        assert_eq!(
            ProjectId::portable(v).map(|p| p.to_string()),
            Ok(format!("id:{}", v.to_ascii_lowercase()))
        );
        for bad in [&v[..35], &v.replace('-', "0"), &format!("{v}0")] {
            assert!(ProjectId::portable(bad).is_err());
        }
    }

    #[test]
    fn a_drive_path_is_local_but_a_longer_host_can_have_an_absolute_path() {
        for path in ["C:/repo", r"d:\repo"] {
            assert_eq!(normalize_remote(path), Err(ProjectError::InvalidRemote));
        }
        assert_eq!(
            normalize_remote("build:/repo.git").as_deref(),
            Ok("build/repo")
        );
        assert_eq!(normalize_remote("x:repo.git").as_deref(), Ok("x/repo"));
    }

    #[test]
    fn port_zero_is_rejected_f516925() {
        for bad in [
            "ssh://git@example.com:0/org/repo.git",
            "https://example.com:0/org/repo.git",
            "ssh://git@[2001:db8::1]:0/org/repo.git",
        ] {
            assert_eq!(
                normalize_remote(bad),
                Err(ProjectError::InvalidRemote),
                "{bad}"
            );
        }
    }
}
