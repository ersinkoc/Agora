//! ADR-0172: a read-only GitHub binding of kind `gh` reads with the machine's own GitHub CLI login. This module holds the two things
//! the node takes from the machine: the token `gh` gives for github.com (decision 2) and the repository the project folder's
//! `origin` names (decision 3). Nothing here writes, keeps or logs the token.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agora_protocol::{Error, ErrorCode};

/// `gh auth token` gets this long, then its whole tree is stopped (decision 2).
const TOKEN_WAIT: Duration = Duration::from_secs(5);
/// At most this much of its output is read (decision 2).
const TOKEN_CAP: u64 = 4 * 1024;

/// Why the machine's `gh` gave no token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GhError {
    /// No `gh` was on the node's PATH when it started.
    Missing,
    /// `gh` ran but gave no token-shaped line for github.com in time: logged out, refused, or no answer.
    LoggedOut,
}

impl GhError {
    pub(crate) fn protocol(self) -> Error {
        Error::new(match self {
            Self::Missing => ErrorCode::GithubGhMissing,
            Self::LoggedOut => ErrorCode::GithubGhLoggedOut,
        })
    }
}

/// What running `gh auth token --hostname github.com` gave: whether it exited 0, and at most [`TOKEN_CAP`] bytes of its output.
/// `None`: it could not be started, or it did not finish within [`TOKEN_WAIT`].
type Run = dyn Fn(&Path) -> Option<(bool, Vec<u8>)> + Send + Sync;

/// The machine's GitHub CLI, found once when the node starts (decision 2 and the security table: a program put on the PATH later
/// is not picked up until the next start).
pub(crate) struct Gh {
    program: Option<PathBuf>,
    run: Box<Run>,
}

impl Gh {
    /// The `gh` on the node's PATH now, if any.
    pub(crate) fn find() -> Self {
        Self {
            program: crate::doctor::locate("gh"),
            run: Box::new(run_token_command),
        }
    }

    /// Tests: a given program (or none) and what running it gives.
    #[cfg(test)]
    pub(crate) fn with(
        program: Option<PathBuf>,
        run: impl Fn(&Path) -> Option<(bool, Vec<u8>)> + Send + Sync + 'static,
    ) -> Self {
        Self {
            program,
            run: Box::new(run),
        }
    }

    /// Whether a `gh` was found at start (`agora doctor`, the plan's first check).
    pub(crate) fn found(&self) -> bool {
        self.program.is_some()
    }

    /// The token `gh` gives for github.com right now, for one poll's requests. The caller drops it when the poll ends.
    pub(crate) fn token(&self) -> Result<String, GhError> {
        let program = self.program.as_deref().ok_or(GhError::Missing)?;
        match (self.run)(program) {
            Some((true, out)) => token_line(&out).ok_or(GhError::LoggedOut),
            _ => Err(GhError::LoggedOut),
        }
    }
}

/// The one token-shaped line of `gh auth token`'s output: 20 to 255 ASCII letters, digits or `_` (every GitHub token form:
/// `gho_…`, `ghp_…`, `github_pat_…`), nothing else on the line. Anything else, including a second line, is not a token.
fn token_line(out: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(out).ok()?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    let line = line.strip_suffix('\r').unwrap_or(line);
    ((20..=255).contains(&line.len())
        && line.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    .then(|| line.to_owned())
}

/// Runs `program auth token --hostname github.com` with no input, its error output dropped, in its own process tree, stopped after
/// [`TOKEN_WAIT`]; at most [`TOKEN_CAP`] bytes of its output are read once it exited.
fn run_token_command(program: &Path) -> Option<(bool, Vec<u8>)> {
    use std::io::Read;
    // `program` is the full path found at start (on Windows the `gh.exe` itself), so nothing is looked up again here.
    let mut command = std::process::Command::new(program);
    command
        .args(["auth", "token", "--hostname", "github.com"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let (mut child, tree) = agora_platform::spawn_bounded_child(&mut command).ok()?;
    let deadline = Instant::now() + TOKEN_WAIT;
    let status = loop {
        match agora_platform::try_wait_group(&mut child) {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                agora_platform::kill_process_tree(&mut child);
                tree.end();
                return None;
            }
        }
    };
    tree.end();
    let mut out = Vec::new();
    child
        .stdout
        .take()?
        .take(TOKEN_CAP)
        .read_to_end(&mut out)
        .ok()?;
    Some((status.success(), out))
}

/// Why a folder's `origin` is not a GitHub repository (`github.remote_not_github`'s `reason`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemoteError {
    /// The folder has no `origin`, or one the node cannot read as a remote.
    None,
    /// `origin` is on another host (the host only, never the whole address: it may carry a user name).
    Host(String),
}

impl RemoteError {
    pub(crate) fn protocol(&self) -> Error {
        let e = Error::new(ErrorCode::GithubRemoteNotGithub);
        match self {
            Self::None => e.with("reason", "none").with("host", ""),
            Self::Host(host) => e.with("reason", "host").with("host", host.as_str()),
        }
    }
}

/// The `owner/name` a github.com `origin` names (https or ssh, any form `normalize_remote` reads), lowercased as GitHub's names
/// are case-insensitive; GitHub's own spelling comes from its answer. `None` for no `origin`. Where the `origin` points, never where
/// ADR-0189's moves table names the project (t-10616).
pub(crate) fn github_repository(origin: Option<&str>) -> Result<String, RemoteError> {
    let normalized = origin
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .and_then(|o| agora_core::normalize_remote_address(o).ok())
        .ok_or(RemoteError::None)?;
    let (host, path) = normalized.split_once('/').ok_or(RemoteError::None)?;
    if host != "github.com" {
        return Err(RemoteError::Host(host.chars().take(253).collect()));
    }
    // A github.com path that is not `owner/name` (GitHub has no nested repositories) names no repository.
    let name = path.to_owned();
    super::repository_name(&name)
        .then_some(name)
        .ok_or(RemoteError::None)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const TOKEN: &str = "gho_0123456789abcdefghijABCDEFGHIJ012345";

    fn gh(out: &'static [u8], ok: bool) -> Gh {
        Gh::with(Some(PathBuf::from("gh")), move |_| Some((ok, out.to_vec())))
    }

    #[test]
    fn a_token_is_one_token_shaped_line() {
        assert_eq!(
            gh(b"gho_0123456789abcdefghijABCDEFGHIJ012345\n", true)
                .token()
                .unwrap(),
            TOKEN
        );
        assert_eq!(
            gh(
                b"github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz\r\n",
                true
            )
            .token()
            .unwrap(),
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz"
        );
        for out in [
            &b""[..],
            b"\n",
            b"short_token\n",
            b"no token: you are not logged into any GitHub hosts\n",
            b"gho_0123456789abcdefghijABCDEFGHIJ012345\nsecond line\n",
            b"gho_0123456789abcdefghij ABCDEFGHIJ012345\n",
            b"\xff\xfe gho_0123456789abcdefghij\n",
        ] {
            assert_eq!(gh(out, true).token(), Err(GhError::LoggedOut), "{out:?}");
        }
    }

    #[test]
    fn no_gh_a_failed_gh_and_one_that_never_answers_give_no_token() {
        let missing = Gh::with(None, |_| panic!("not run without a program"));
        assert!(!missing.found());
        assert_eq!(missing.token(), Err(GhError::Missing));
        // A logged-out `gh` exits non-zero, whatever it printed.
        assert_eq!(gh(TOKEN.as_bytes(), false).token(), Err(GhError::LoggedOut));
        let hung = Gh::with(Some(PathBuf::from("gh")), |_| None);
        assert!(hung.found());
        assert_eq!(hung.token(), Err(GhError::LoggedOut));
        assert_eq!(GhError::Missing.protocol().code, ErrorCode::GithubGhMissing);
        assert_eq!(
            GhError::LoggedOut.protocol().code,
            ErrorCode::GithubGhLoggedOut
        );
    }

    #[test]
    fn only_a_github_com_origin_names_a_repository() {
        for origin in [
            "https://github.com/Owner/Repo.git",
            "git@github.com:Owner/Repo.git",
            "ssh://git@github.com/owner/repo",
            "https://user@github.com/owner/repo/",
        ] {
            assert_eq!(
                github_repository(Some(origin)).as_deref(),
                Ok("owner/repo"),
                "{origin}"
            );
        }
        assert_eq!(github_repository(None), Err(RemoteError::None));
        assert_eq!(github_repository(Some("  ")), Err(RemoteError::None));
        assert_eq!(
            github_repository(Some("not a remote")),
            Err(RemoteError::None)
        );
        assert_eq!(
            github_repository(Some("https://oauth2:secret@gitlab.com/o/r.git")),
            Err(RemoteError::Host("gitlab.com".into()))
        );
        // A nested path is not a GitHub repository.
        assert_eq!(
            github_repository(Some("https://github.com/o/r/extra")),
            Err(RemoteError::None)
        );
        let e = RemoteError::Host("gitlab.com".into()).protocol();
        assert_eq!(e.code, ErrorCode::GithubRemoteNotGithub);
        assert!(!format!("{e:?}").contains("secret"));
    }

    /// t-10616: GitHub is asked for the repository where the `origin` says it is. ADR-0189's moves table names a project (its id), never
    /// the address: 0.3.85 asked GitHub for the table's new name, which does not exist yet, and every GitHub read failed.
    #[test]
    fn a_repository_in_the_moves_table_is_asked_for_where_its_origin_points() {
        for (old, _) in agora_core::project::KNOWN_MOVES {
            let path = old.strip_prefix("github.com/").unwrap();
            for origin in [
                format!("https://{old}.git"),
                format!("git@github.com:{path}.git"),
            ] {
                assert_eq!(
                    github_repository(Some(&origin)).as_deref(),
                    Ok(path),
                    "{origin}"
                );
            }
        }
        assert_eq!(
            github_repository(Some("https://github.com/ersinkoc/Agora")).as_deref(),
            Ok("ersinkoc/agora")
        );
    }
}
