//! ADR-0172 decisions 3 and 4: the plan, the connect and the disconnect of a project's read-only GitHub binding on this machine. The
//! plan and the connect read the project folder's own `origin` and ask GitHub, through the machine's own `gh` login and
//! `gh_read::GhRead`, for that repository; the connect then writes `[[gh_bindings]]` with GitHub's numeric id. A connect from the hub
//! arrives here only after its signature was checked where the hub's commands enter (`grants::github_connect_action`); from the
//! local socket it is the owner's own (`agora github connect`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agora_protocol::v1::{
    ProjectGitHubConnect, ProjectGitHubConnectPlan, ProjectGitHubConnectPlanResult,
    ProjectGitHubConnected, ProjectGitHubDisconnect,
};
use agora_protocol::{Error, ErrorCode};

use super::gh::{github_repository, RemoteError};
use super::gh_config::{self, EditError};
use super::gh_read::{GhRead, Repository};
use super::{GetGitHub, GhToken, PollError};

/// The machine's view of one project for a connect: the folders it holds of it, and each folder's `origin`.
pub(crate) struct Here<'a> {
    pub(crate) folders: Vec<PathBuf>,
    pub(crate) origin: &'a dyn Fn(&Path) -> Option<String>,
}

pub(crate) struct GhConnect {
    node_id: String,
    data: PathBuf,
    /// The node's policy file, read again at each command. `None` (tests): reading is on.
    policy: Option<PathBuf>,
    /// When each repository was last planned (lower case `owner/name`, ms): the plan is unsigned, yet it starts `gh` and spends the
    /// person's GitHub quota, so the hub (or a script on it) gets at most one per repository per [`PLAN_EVERY_MS`].
    planned: Mutex<HashMap<String, u64>>,
}

/// The least time between two plans of one repository.
pub(crate) const PLAN_EVERY_MS: u64 = 10_000;

/// Whether this machine offers `github.gh_read.v1` now (`github.gh_read`, read again at each dial). `None` (no data folder): not
/// offered.
pub fn gh_read_offered_for(data: Option<&Path>) -> bool {
    data.is_some_and(|d| {
        !crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).gh_read_off
    })
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn project_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}

/// What GitHub said, as a code: a token GitHub refused is a logged-out `gh`; a refusal for the rate is said as such; anything else
/// (GitHub unreachable, the repository not visible to that login) is an incident with no detail, as for the App's reads.
fn read_error(error: PollError) -> Error {
    match error {
        PollError::Unauthorized => Error::new(ErrorCode::GithubGhLoggedOut),
        PollError::RateLimited(_) => Error::new(ErrorCode::RateLimited).with("limit", 1_i64),
        PollError::Unavailable => {
            Error::new(ErrorCode::Internal).with("incident_id", "github.read")
        }
    }
}

fn edit_error(error: EditError) -> Error {
    match error {
        // A project with an App binding here reads already; binding it twice is a configuration error (decision 1).
        EditError::AppBound => invalid("project_id"),
        EditError::Invalid => invalid("github.toml"),
        EditError::Io => Error::new(ErrorCode::Internal).with("incident_id", "github.config"),
    }
}

impl GhConnect {
    pub(crate) fn new(node_id: &str, data: &Path, policy: Option<PathBuf>) -> Self {
        Self {
            node_id: node_id.to_owned(),
            data: data.to_owned(),
            policy,
            planned: Mutex::new(HashMap::new()),
        }
    }

    fn policy_allows(&self) -> Result<(), Error> {
        let off = self
            .policy
            .as_deref()
            .is_some_and(|path| crate::daemon::read_policy(path).gh_read_off);
        if off {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "gh_read_off")
                .with("node_id", self.node_id.as_str()));
        }
        Ok(())
    }

    /// The `owner/name` a folder of the project names as its `origin`: the first folder with a github.com one. With none, why not, as
    /// the first folder says it (no folder of the project here reads as no `origin`).
    fn repository_here(here: &Here<'_>) -> Result<String, Error> {
        let mut first = None;
        for folder in &here.folders {
            match github_repository((here.origin)(folder).as_deref()) {
                Ok(name) => return Ok(name),
                Err(e) => {
                    first.get_or_insert(e);
                }
            }
        }
        Err(first.unwrap_or(RemoteError::None).protocol())
    }

    /// Refuses a plan of `name` less than [`PLAN_EVERY_MS`] after the last one, before `gh` starts; otherwise counts this one. A
    /// project's every spelling reads the same folder, so the bound follows the repository, not the project id.
    fn plan_allowed(&self, name: &str, now_ms: u64) -> Result<(), Error> {
        // A poisoned lock only means a panic elsewhere while it was held; the map is still a plain map.
        let mut planned = self.planned.lock().unwrap_or_else(|e| e.into_inner());
        // An entry from a clock set back never blocks: only one in the last window counts.
        planned.retain(|_, at| *at <= now_ms && now_ms < at.saturating_add(PLAN_EVERY_MS));
        let key = name.to_ascii_lowercase();
        if planned.contains_key(&key) {
            return Err(
                Error::new(ErrorCode::RateLimited).with("limit", (60_000 / PLAN_EVERY_MS) as i64)
            );
        }
        planned.insert(key, now_ms);
        Ok(())
    }

    /// `plan_at`: the time of a plan, bounded per repository; a connect (signed, its nonce spent once) is not.
    fn read(
        &self,
        project_id: &str,
        here: &Here<'_>,
        api: &impl GetGitHub,
        gh_token: GhToken<'_>,
        plan_at: Option<u64>,
    ) -> Result<(String, Repository), Error> {
        self.policy_allows()?;
        if !project_id_ok(project_id) {
            return Err(invalid("project_id"));
        }
        let name = Self::repository_here(here)?;
        if let Some(now_ms) = plan_at {
            self.plan_allowed(&name, now_ms)?;
        }
        let token = gh_token().map_err(super::gh::GhError::protocol)?;
        let repository = GhRead(api)
            .repository_by_name(&name, &token)
            .map_err(read_error)?;
        Ok((name, repository))
    }

    /// The plan: which repository this machine would bind the project to, read now. It changes nothing, and runs at most once per
    /// repository per [`PLAN_EVERY_MS`] (`now_ms`).
    pub(crate) fn plan(
        &self,
        p: &ProjectGitHubConnectPlan,
        here: &Here<'_>,
        api: &impl GetGitHub,
        gh_token: GhToken<'_>,
        now_ms: u64,
    ) -> Result<ProjectGitHubConnectPlanResult, Error> {
        let (_, repository) = self.read(&p.project_id, here, api, gh_token, Some(now_ms))?;
        Ok(ProjectGitHubConnectPlanResult {
            repository: repository.full_name,
            repository_id: repository.id,
            private: repository.private,
        })
    }

    /// The connect: the folder's `origin` must still name the repository the owner signed (compared as GitHub compares names, without
    /// case); then the binding is written with GitHub's numeric id, which it follows from then on.
    pub(crate) fn connect(
        &self,
        c: &ProjectGitHubConnect,
        here: &Here<'_>,
        api: &impl GetGitHub,
        gh_token: GhToken<'_>,
    ) -> Result<ProjectGitHubConnected, Error> {
        if !super::repository_name(&c.repository) {
            return Err(invalid("repository"));
        }
        let (name, repository) = self.read(&c.project_id, here, api, gh_token, None)?;
        if !name.eq_ignore_ascii_case(&c.repository) {
            return Err(
                Error::new(ErrorCode::GithubRepositoryMismatch).with("repository", name.as_str())
            );
        }
        gh_config::connect(&self.data, &c.project_id, repository.id).map_err(edit_error)?;
        Ok(ProjectGitHubConnected {
            repository: repository.full_name,
            repository_id: repository.id,
            private: repository.private,
        })
    }

    /// The disconnect: this machine's read-only binding of the project goes; an App binding is never touched. `Some(repository id)`:
    /// one was removed.
    pub(crate) fn disconnect(&self, d: &ProjectGitHubDisconnect) -> Result<Option<u64>, Error> {
        if !project_id_ok(&d.project_id) {
            return Err(invalid("project_id"));
        }
        let held = super::Config::load_gh(&self.data)
            .into_iter()
            .find(|b| agora_core::same_project(&b.project_id, &d.project_id))
            .map(|b| b.repository_id);
        if held.is_none() {
            return Ok(None);
        }
        gh_config::disconnect(&self.data, &d.project_id).map_err(edit_error)?;
        Ok(held)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::github::Response;
    use serde_json::{json, Value};
    use std::cell::RefCell;

    struct Fake {
        calls: RefCell<Vec<String>>,
        status: u16,
    }

    impl GetGitHub for Fake {
        fn request(
            &self,
            path: &str,
            _credential: &str,
            _post: Option<Value>,
        ) -> Result<Response, PollError> {
            self.calls.borrow_mut().push(path.into());
            Ok(Response {
                status: self.status,
                retry_after: None,
                value: json!({"id": 14, "node_id": "R_14", "full_name": "Owner/Repo", "private": true}),
            })
        }
    }

    fn github(status: u16) -> Fake {
        Fake {
            calls: RefCell::default(),
            status,
        }
    }

    fn data_folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agora-gh-connect-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn token() -> Result<String, super::super::gh::GhError> {
        Ok("gho_testtoken0123456789".into())
    }

    fn here(origin: &'static str) -> impl Fn(&Path) -> Option<String> {
        move |_| (!origin.is_empty()).then(|| origin.to_owned())
    }

    #[test]
    fn a_plan_reads_the_folders_origin_and_github_and_writes_nothing() {
        let data = data_folder("plan");
        let gh = GhConnect::new("n", &data, None);
        let origin = here("git@github.com:owner/repo.git");
        let at = Here {
            folders: vec![PathBuf::from("/p")],
            origin: &origin,
        };
        let fake = github(200);
        let plan = gh
            .plan(
                &ProjectGitHubConnectPlan {
                    project_id: "id:p".into(),
                },
                &at,
                &fake,
                &token,
                0,
            )
            .unwrap();
        assert_eq!(
            plan,
            ProjectGitHubConnectPlanResult {
                repository: "Owner/Repo".into(),
                repository_id: 14,
                private: true
            }
        );
        assert_eq!(*fake.calls.borrow(), ["/repos/owner/repo"]);
        assert!(!data.join("github.toml").exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_plan_says_why_it_cannot_read() {
        let data = data_folder("why");
        let gh = GhConnect::new("n", &data, None);
        // Each plan its own turn, so the bound per repository never answers here.
        let turn = std::cell::Cell::new(0);
        let plan =
            |origin: &'static str, folders: Vec<PathBuf>, status: u16, gh_token: GhToken<'_>| {
                turn.set(turn.get() + PLAN_EVERY_MS);
                let origin = here(origin);
                let at = Here {
                    folders,
                    origin: &origin,
                };
                gh.plan(
                    &ProjectGitHubConnectPlan {
                        project_id: "id:p".into(),
                    },
                    &at,
                    &github(status),
                    gh_token,
                    turn.get(),
                )
                .unwrap_err()
                .code
            };
        let p = || vec![PathBuf::from("/p")];
        assert_eq!(plan("", p(), 200, &token), ErrorCode::GithubRemoteNotGithub);
        assert_eq!(
            plan("", vec![], 200, &token),
            ErrorCode::GithubRemoteNotGithub
        );
        assert_eq!(
            plan("https://gitlab.com/o/r.git", p(), 200, &token),
            ErrorCode::GithubRemoteNotGithub
        );
        let missing = || Err(super::super::gh::GhError::Missing);
        let logged_out = || Err(super::super::gh::GhError::LoggedOut);
        assert_eq!(
            plan("https://github.com/o/r", p(), 200, &missing),
            ErrorCode::GithubGhMissing
        );
        assert_eq!(
            plan("https://github.com/o/r", p(), 200, &logged_out),
            ErrorCode::GithubGhLoggedOut
        );
        assert_eq!(
            plan("https://github.com/o/r", p(), 401, &token),
            ErrorCode::GithubGhLoggedOut
        );
        assert_eq!(
            plan("https://github.com/o/r", p(), 404, &token),
            ErrorCode::Internal
        );
        // The policy, read at each command.
        let policy = data.join("policy.toml");
        std::fs::write(&policy, "github.gh_read = off\n").unwrap();
        let off = GhConnect::new("n", &data, Some(policy));
        let origin = here("https://github.com/o/r");
        let at = Here {
            folders: p(),
            origin: &origin,
        };
        let refused = off
            .plan(
                &ProjectGitHubConnectPlan {
                    project_id: "id:p".into(),
                },
                &at,
                &github(200),
                &token,
                0,
            )
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NodePolicyDenied);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_connect_binds_the_signed_repository_and_a_disconnect_removes_it() {
        let data = data_folder("connect");
        let gh = GhConnect::new("n", &data, None);
        let origin = here("https://github.com/owner/repo.git");
        let at = Here {
            folders: vec![PathBuf::from("/p")],
            origin: &origin,
        };
        let connect = |repository: &str| ProjectGitHubConnect {
            project_id: "id:p".into(),
            repository: repository.into(),
            authorization: None,
        };
        // Another repository than the folder's: nothing is written.
        let mismatch = gh
            .connect(&connect("Owner/Other"), &at, &github(200), &token)
            .unwrap_err();
        assert_eq!(mismatch.code, ErrorCode::GithubRepositoryMismatch);
        assert!(!data.join("github.toml").exists());
        let connected = gh
            .connect(&connect("Owner/Repo"), &at, &github(200), &token)
            .unwrap();
        assert_eq!(connected.repository_id, 14);
        let bound = super::super::Config::load_gh(&data);
        assert_eq!(bound.len(), 1);
        assert_eq!(
            (bound[0].project_id.as_str(), bound[0].repository_id),
            ("id:p", 14)
        );
        assert_eq!(
            gh.disconnect(&ProjectGitHubDisconnect {
                project_id: "id:p".into()
            })
            .unwrap(),
            Some(14)
        );
        assert_eq!(
            gh.disconnect(&ProjectGitHubDisconnect {
                project_id: "id:p".into()
            })
            .unwrap(),
            None
        );
        assert!(super::super::Config::load_gh(&data).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The plan is unsigned but starts `gh` and spends the person's GitHub quota: one plan per repository per [`PLAN_EVERY_MS`], said
    /// before `gh` starts, whatever project id names it; another repository, or the same one after the wait, reads again.
    #[test]
    fn a_plan_of_one_repository_runs_once_per_ten_seconds() {
        let data = data_folder("bound");
        let gh = GhConnect::new("n", &data, None);
        let fake = github(200);
        let started = std::cell::Cell::new(0);
        let gh_token = || {
            started.set(started.get() + 1);
            token()
        };
        let plan = |project: &str, origin: &'static str, now: u64| {
            let origin = here(origin);
            let at = Here {
                folders: vec![PathBuf::from("/p")],
                origin: &origin,
            };
            gh.plan(
                &ProjectGitHubConnectPlan {
                    project_id: project.into(),
                },
                &at,
                &fake,
                &gh_token,
                now,
            )
            .map(|p| p.repository_id)
            .map_err(|e| e.code)
        };
        let repo = "https://github.com/owner/repo";
        assert_eq!(plan("id:p", repo, 1_000), Ok(14));
        assert_eq!(
            plan("id:p", repo, 1_000 + PLAN_EVERY_MS - 1),
            Err(ErrorCode::RateLimited)
        );
        // Another spelling of the project, or of the repository, is the same repository.
        assert_eq!(
            plan("id:q", "git@github.com:Owner/Repo.git", 2_000),
            Err(ErrorCode::RateLimited)
        );
        assert_eq!(started.get(), 1, "a refused plan started gh");
        assert_eq!(
            plan("id:p", "https://github.com/owner/other", 2_000),
            Ok(14)
        );
        assert_eq!(plan("id:p", repo, 1_000 + PLAN_EVERY_MS), Ok(14));
        // A clock set back does not hold the repository until it catches up.
        assert_eq!(plan("id:p", repo, 500), Ok(14));
        assert_eq!(started.get(), 4);
        assert_eq!(fake.calls.borrow().len(), 4);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// ADR-0172 decision 5: a policy file that cannot be read switches reading off for the plan and the connect alike, the same path
    /// for the machine's own CLI (`agora node github connect`, over the local socket) and the window's signed connect; no policy file
    /// keeps the default, `owner`. Nothing reaches GitHub or the configuration.
    #[test]
    fn an_unreadable_policy_file_refuses_the_plan_and_the_connect() {
        let data = data_folder("unreadable");
        // A folder where the file belongs: it exists, and reading it fails.
        let unreadable = data.join("policy-folder");
        std::fs::create_dir_all(&unreadable).unwrap();
        let origin = here("https://github.com/owner/repo");
        let at = Here {
            folders: vec![PathBuf::from("/p")],
            origin: &origin,
        };
        let fake = github(200);
        let try_both = |gh: &GhConnect| {
            let plan = gh
                .plan(
                    &ProjectGitHubConnectPlan {
                        project_id: "id:p".into(),
                    },
                    &at,
                    &fake,
                    &token,
                    0,
                )
                .map(|_| ())
                .map_err(|e| e.code);
            let connect = gh
                .connect(
                    &ProjectGitHubConnect {
                        project_id: "id:p".into(),
                        repository: "owner/repo".into(),
                        authorization: None,
                    },
                    &at,
                    &fake,
                    &token,
                )
                .map(|_| ())
                .map_err(|e| e.code);
            (plan, connect)
        };
        let off = GhConnect::new("n", &data, Some(unreadable.clone()));
        assert_eq!(
            try_both(&off),
            (
                Err(ErrorCode::NodePolicyDenied),
                Err(ErrorCode::NodePolicyDenied)
            )
        );
        assert!(fake.calls.borrow().is_empty());
        assert!(!data.join("github.toml").exists());
        // Nor is the capability offered on the next dial.
        let home = data.join("home");
        std::fs::create_dir_all(home.join(crate::daemon::POLICY_FILE)).unwrap();
        assert!(!gh_read_offered_for(Some(&home)));
        let default = GhConnect::new("n", &data, Some(data.join("no-such-policy")));
        assert_eq!(try_both(&default), (Ok(()), Ok(())));
        let _ = std::fs::remove_dir_all(&data);
    }
}
