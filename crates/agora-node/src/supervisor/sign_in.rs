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
            .and_then(|k| driver_of(&k.manifest, &self.sandbox.node_paths()))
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

/// The id of the terminal sign-in of pending sign-in `agent` (`signin-agent-N`); its terminal is `t-signin-agent-N`.
pub fn sign_in_terminal_id(agent: &AgentId) -> AgentId {
    AgentId::new(format!("{SIGN_IN_PREFIX}{}", agent.as_str()))
}

const SIGN_IN_PREFIX: &str = "signin-";

/// t-10842: whether `id` is a terminal sign-in's own ([`sign_in_terminal_id`]), never an agent's: agents' ids are the node's
/// `agent-N`.
pub fn is_sign_in_terminal_id(id: &str) -> bool {
    id.strip_prefix(SIGN_IN_PREFIX)
        .is_some_and(|agent| !agent.is_empty())
}

impl Supervisor {
    /// t-606 step B: runs a terminal sign-in method of pending sign-in `agent` (of `kind`, in `folder` of `project`): the kind's own ACP
    /// program (`[structured] acp`) with the method's `args` appended as separate arguments and its `env` set, launched as the agent's
    /// own terminal would be (the account chosen for the kind, the same confinement, the node's scrubbed variables), never through the
    /// holder. Its terminal is kept by [`sign_in_terminal_id`] until [`Self::end_sign_in_terminal`]. Refused as that start would be.
    pub fn start_sign_in_terminal(
        &mut self,
        agent: &AgentId,
        kind: &str,
        project: &str,
        folder: &Path,
        args: &[String],
        env: &[(String, String)],
    ) -> Result<AgentId, SupervisorError> {
        let id = sign_in_terminal_id(agent);
        if self.sign_in_terminals.contains_key(&id) {
            return Err(SupervisorError::StillRunning(id));
        }
        let (mut argv, acp_env, dirs) = self
            .kinds
            .get(kind)
            .and_then(|k| {
                let acp = k.manifest.structured.as_ref()?.acp.as_ref()?;
                Some((
                    acp,
                    crate::manifests::install_dirs(&k.manifest, &self.sandbox.node_paths()),
                ))
            })
            .filter(|(acp, _)| !acp.argv.is_empty())
            .map(|(acp, dirs)| (acp.argv.clone(), acp.env.clone(), dirs))
            .ok_or_else(|| SupervisorError::UnknownKind(kind.to_string()))?;
        // #1262: the program as the agent's own start finds it, its install folders included.
        if let Some(first) = argv.first_mut() {
            *first = crate::doctor::start_program_with(
                &agora_adapters::package::agora_home(),
                first,
                &dirs,
            );
        }
        let mut extra_env: Vec<(String, String)> = acp_env.into_iter().collect();
        for (k, v) in env {
            extra_env.retain(|(a, _)| a != k);
            extra_env.push((k.clone(), v.clone()));
        }
        let extras = Extras {
            argv: args.to_vec(),
            env: extra_env,
            not_held: true,
            ..Extras::default()
        };
        // Launched as the agent's own start would be (its account, its confinement), but its process is written down under the
        // sign-in's own id (t-10842): it is never taken for the waiting agent's process after a crash.
        let mut terminal = self
            .plan_terminal(agent, project, kind, &argv, folder, &extras)?
            .recorded_as(id.clone())
            .spawn(None)?;
        terminal.list_in(
            &self.terminals,
            crate::terminal::TerminalKey::SignIn(id.as_str().to_string()),
        );
        self.sign_in_terminals.insert(id.clone(), terminal);
        Ok(id)
    }

    /// The terminal of a running terminal sign-in, by its id (`signin-agent-N`): for its stream, its input and its size only.
    pub fn sign_in_terminal(&self, id: &AgentId) -> Option<&TerminalHandle> {
        self.sign_in_terminals.get(id)
    }

    /// Ends a terminal sign-in's terminal (killed if it still runs) and says how its program exited (`None`: not known).
    pub fn end_sign_in_terminal(&mut self, id: &AgentId) -> Option<agora_platform::ExitStatus> {
        let t = self.sign_in_terminals.remove(id)?;
        if t.exit_status().is_none() {
            let _ = t.kill();
        }
        t.exit_status()
    }
}
