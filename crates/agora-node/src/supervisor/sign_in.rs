//! t-606 (ADR-0092 decision 4, option A): the ACP bridge a sign-in runs, made as the agent's start makes it.

use super::*;

/// What signing a pending start's agent in with an agent method runs: its kind's ACP bridge, made as [`Supervisor::start_selected_with_options`]
/// makes it for that start (the same program, the account the owner chose for the kind, the same confinement, in the same folder),
/// so the agent signs in where it will run. Made under the supervisor's lock, run off it ([`SignInRun::authenticate`]).
pub struct SignInRun {
    config: AdapterConfig,
    git_config: Option<crate::gitconfig::LaunchFile>,
}

impl Supervisor {
    /// [`SignInRun`] for pending sign-in `id` (the id its start had) of `kind`, in `folder` of `project`. Refused as that start would
    /// be refused now (an unknown kind, a kind that cannot be confined as the policy asks, an account that cannot be used).
    pub fn sign_in_run(
        &mut self,
        id: &AgentId,
        kind: &str,
        project: &str,
        folder: &Path,
    ) -> Result<SignInRun, SupervisorError> {
        self.refuse_unconfinable(project, kind)?;
        let spec = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.driver(&bridge_program()))
            .filter(|s| !s.command.is_empty())
            .ok_or_else(|| SupervisorError::UnknownKind(kind.to_string()))?;
        // The account's confinement hold is written as for the start (the sign-in runs confined as the start will). It also notes the
        // account and level under this id; when the start then does not happen, they stay on an id that never started, which nothing
        // reads (the supervisor's list keeps them only for agents it runs).
        let account = self.launch_account(id, project, kind)?;
        let (profile, git_config) =
            self.adapter_sandbox(project, kind, folder, &spec.command[0], account.as_ref())?;
        let runner = self.runner_folder(kind, id)?;
        let config = adapter_config(
            &spec,
            folder,
            profile,
            None,
            self.credential_vars(kind, account.as_ref()),
            runner.as_deref(),
        )?;
        Ok(SignInRun { config, git_config })
    }
}

impl SignInRun {
    /// Starts the bridge (never in the holder: it ends here), initializes it as a node that signs agents in, and asks it to sign the
    /// agent in with `method_id` (`auth/authenticate`; the bridge refuses a method the agent did not list as an agent method). The
    /// bridge is ended either way. `wait`: how long the agent may take (a browser sign-in waits for the person).
    pub fn authenticate(self, method_id: &str, wait: Duration) -> Result<(), SupervisorError> {
        const INIT: Duration = Duration::from_secs(30);
        let adapter =
            Adapter::spawn(&self.config).map_err(|e| SupervisorError::Spawn(e.to_string()))?;
        let result = adapter
            .initialize(&["chat", crate::sign_ins::CAPABILITY], "en", INIT)
            .and_then(|_| {
                adapter.call(
                    "auth/authenticate",
                    serde_json::json!({ "methodId": method_id }),
                    wait,
                )
            })
            .map(|_| ())
            .map_err(adapter_error);
        discard_adapter(adapter, self.git_config);
        result
    }
}
