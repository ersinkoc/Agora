//! The supervisor's settings and hooks: roots, policies, sandboxes, credentials and the callbacks the daemon installs.

use super::*;

#[derive(Default)]
pub(super) struct HookLaunch {
    pub(super) args: Vec<String>,
    pub(super) read: Vec<PathBuf>,
    pub(super) session_commands: Vec<String>,
    pub(super) native_claude_hooks: Option<super::spawn_plan::NativeClaudeHooks>,
    /// ADR-0050 Amendment D (t-10581 S3): a confined agent's hooks file, granted by handle for its run (Windows) instead of `read`.
    pub(super) hook_settings: Option<agora_platform::HookSettings>,
    /// ADR-0200 layer 1: the binding of the permission hook entry the node installs for this launch, when the kind has one
    /// ([`agora_adapters::manifest::HooksSpec::permission_ask`]); its writer puts it into that entry's command.
    pub(super) ask_binding: Option<String>,
}

/// ADR-0050 Amendment D: the grant journal of the hooks folder `root` (`<data>/hooks`): `<data>/hook-grants`, beside it.
pub(crate) fn hook_journal(root: &Path) -> PathBuf {
    root.parent()
        .map_or_else(|| root.join("grants"), |data| data.join("hook-grants"))
}

/// The fixed endings of an agent's second hooks file, `<agent>.<ending>.json` beside its `<agent>.json`: the PowerShell hooks (t-6723) and
/// the hooks the tool starts without a shell (t-19338). Who writes one names it from here, so the removals below and the sweep at a
/// node's start ([`hooks_file_agent`]) know every one.
const POWERSHELL_HOOKS: &str = "powershell";
const DIRECT_HOOKS: &str = "direct";
const SECOND_HOOKS: [&str; 2] = [POWERSHELL_HOOKS, DIRECT_HOOKS];

fn is_hook_leaf(hex: &str) -> bool {
    hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The agent the hooks file `name` belongs to: of `<agent>.json`, `<agent>.<16 hex>.json` (a confined Windows run's, ADR-0050
/// Amendment D) and the second files above. `None` for a name without `.json`.
pub(crate) fn hooks_file_agent(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".json")?;
    Some(
        stem.rsplit_once('.')
            .filter(|(_, end)| is_hook_leaf(end) || SECOND_HOOKS.contains(end))
            .map_or(stem, |(agent, _)| agent),
    )
}

/// t-10581 S3: whether `name` is one of `agent`'s hooks files granted by handle, `<agent>.<16 hex>.json` (a fresh one per start), and
/// never another agent's whose id merely begins with this one's (`agent-1` and `agent-12.<hex>.json`).
fn is_hook_leaf_of(name: &str, agent: &str) -> bool {
    name.strip_prefix(agent)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(is_hook_leaf)
}

/// ADR-0118 step 4 and t-10581 S3: removes `agent`'s hooks files in `dir` (`<agent>.json`, its second files, and the
/// ones granted by handle). A file still held by a confined run's grant (Windows holds it without delete sharing until the grant is taken back, on a thread of its own
/// once the run's job is empty, up to 10 s after the run ends) cannot go yet: those exact files, each named afresh for its run, are
/// tried again for a while ([`HELD_RETRY`]), so never a later run's file; `<agent>.json`, which a restart writes again under the same
/// name, is tried once only. A file still held after that goes with the next removal.
pub(crate) fn remove_hooks_files(dir: &Path, agent: &str) {
    // The fixed names are tried once only: a restart writes the same names again, which a later retry must never take.
    let _ = std::fs::remove_file(dir.join(format!("{agent}.json")));
    for ending in SECOND_HOOKS {
        let _ = std::fs::remove_file(dir.join(format!("{agent}.{ending}.json")));
    }
    let mut held: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name()
                .to_str()
                .is_some_and(|n| is_hook_leaf_of(n, agent))
            {
                let path = e.path();
                if std::fs::remove_file(&path).is_err() && path.exists() {
                    held.push(path);
                }
            }
        }
    }
    debug_assert!(held.iter().all(|p| p
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| is_hook_leaf_of(n, agent))));
    if held.is_empty() {
        return;
    }
    // CI 50507649864: the run's end said Stopped before its grant thread let the file go, and the file outlived its agent.
    let _ = std::thread::Builder::new()
        .name("hooks-file-retry".into())
        .spawn(move || {
            let end = std::time::Instant::now() + HELD_RETRY;
            while !held.is_empty() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(200));
                held.retain(|p| std::fs::remove_file(p).is_err() && p.exists());
            }
        });
}

/// How long [`remove_hooks_files`] keeps trying a file a run's grant still held: longer than the grant's own wait for its job (10 s).
pub(crate) const HELD_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// t-12359: the permission ask binding in `agent`'s newest hooks file in `root`, for a take-up from the holder: the process it kept
/// read that binding at its launch, so a new one in its place would refuse its questions (`binding`). Only the newest file counts: it is
/// the one the process was started with, and an older one left behind says nothing about it. Read as the node's own file (never through
/// a link, bounded), and only a word [`agora_adapters::inject::ask_binding_word`] accepts is used.
pub(super) fn saved_ask_binding(root: &Path, agent: &str) -> Option<String> {
    use std::io::Read as _;
    const MAX: u64 = 1 << 20;
    let fixed = format!("{agent}.json");
    let newest = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n == fixed || is_hook_leaf_of(n, agent))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()?
        .1;
    let mut text = String::new();
    agora_platform::open_read_no_follow(&newest)
        .ok()?
        .take(MAX)
        .read_to_string(&mut text)
        .ok()?;
    agora_adapters::inject::ask_binding_in_settings(&text)
}

/// The held agents, and of each its holder's process where that is known ([`Supervisor::held_agents`]).
pub type HeldAgents = (Vec<AgentId>, std::collections::HashMap<AgentId, (u32, u64)>);

impl Supervisor {
    /// ADR-0118 step 4: where each agent's hooks file is written (`<root>/<agent>.json`, readable by this user only and by that agent).
    pub fn set_hooks_root(&mut self, root: PathBuf) {
        self.hooks_root = Some(std::path::absolute(&root).unwrap_or(root));
    }

    /// ADR-0118 step 4: the hooks file of a kind with `[hooks]`, written for this launch, the arguments that name it, and what a
    /// confined agent must read for it (the file, and the node's own program its commands run); nothing when reports are off, the
    /// agent has no mesh endpoint, or the node has no folder for them. Decision 8: a confined agent is given the file alone, read only,
    /// where the system can open one file below the node's folders ([`agora_platform::NODE_FILE_GRANT_WHEN_CONFINED`]: Linux and macOS).
    /// On Windows (ADR-0050 Amendment D, [`agora_platform::HOOK_SETTINGS_BY_HANDLE`]) a confined agent's file has a fresh name for each
    /// start and is granted by handle for as long as its run lives ([`HookLaunch::hook_settings`], never `read`); a grant that cannot be
    /// made starts the run without it, on its screen. Hooks given as arguments keep a confined Windows agent to its screen: Codex runs
    /// them in PowerShell, which does not start in a confined agent (ADR-0050's note of 2026-12-14, t-6742; t-10760).
    ///
    /// ADR-0091 step 4: a kind with `[status_line]` gets its status line reporter in the same file (one file, one flag: the tool is
    /// not known to take two), on the same terms; the person's own status line, from their user-level settings only, is chained.
    pub(super) fn hooks_for(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        endpoint: Option<&agora_adapters::inject::Endpoint>,
        existing_binding: Option<&str>,
    ) -> Result<HookLaunch, SupervisorError> {
        let manifest = self.kinds.get(kind).map(|k| &k.manifest);
        let status = manifest.and_then(|m| {
            m.status_line.as_ref().and_then(|spec| {
                let from_env = |name| {
                    m.process
                        .env
                        .get(name)
                        .map(std::ffi::OsString::from)
                        .or_else(|| std::env::var_os(name))
                };
                let bash = spec.windows_bash_env.as_deref().and_then(from_env);
                let shell = agora_platform::status_line_shell(
                    spec.windows_bash_env.is_some(),
                    bash.as_deref(),
                )?;
                Some((spec, shell))
            })
        });
        // ADR-0118 step 5 (t-2569): hooks given as arguments go where the platform knows the shell the tool runs them in (on Windows,
        // PowerShell when the manifest says so and one is there). A hooks file goes where its POSIX quoting is read: Unix, and on
        // Windows (t-5183) a kind whose tool runs its hooks in Git Bash, when the node finds that Git Bash for the status line too (the
        // file holds both, quoted for one shell). Without Git Bash this first file contains only the status line.
        // The native fallback, when declared, is selected later for the executable actually spawned.
        let (hooks, hook_shell) = match manifest.and_then(|m| m.hooks.as_ref()) {
            Some(h) if agora_adapters::manifest::HOOK_FLAG_FORMATS.contains(&h.format.as_str()) => {
                match agora_platform::hook_shell(h.windows_shell.as_deref() == Some("powershell")) {
                    Some(shell) => (Some(h), shell),
                    None => (None, agora_platform::HookShell::Posix),
                }
            }
            Some(h) if agora_platform::HOOK_COMMANDS_POSIX => {
                (Some(h), agora_platform::HookShell::Posix)
            }
            Some(h)
                if h.windows_shell.as_deref() == Some("git_bash")
                    && matches!(
                        status,
                        Some((_, agora_platform::StatusLineShell::GitBash(_)))
                    ) =>
            {
                (Some(h), agora_platform::HookShell::GitBash)
            }
            _ => (None, agora_platform::HookShell::Posix),
        };
        let sandboxed = self.sandbox.level_for(project, kind) != crate::sandbox::Level::Off;
        let by_handle = sandboxed && agora_platform::HOOK_SETTINGS_BY_HANDLE;
        let confined = sandboxed && !agora_platform::NODE_FILE_GRANT_WHEN_CONFINED && !by_handle;
        let (Some(endpoint), Some(root), false, false, true) = (
            endpoint,
            self.hooks_root.as_ref(),
            self.self_report_off,
            confined,
            hooks.is_some() || status.is_some(),
        ) else {
            return Ok(HookLaunch::default());
        };
        // t-2321: hooks given as arguments (Codex's `-c hooks.<Event>=[…]`) need no file; a confined agent runs the node's program.
        if let Some(h) = hooks
            .filter(|h| agora_adapters::manifest::HOOK_FLAG_FORMATS.contains(&h.format.as_str()))
        {
            if by_handle {
                return Ok(HookLaunch::default());
            }
            let args = match h.format.as_str() {
                "codex_config_flags" => {
                    agora_adapters::inject::codex_config_flags_for(h, &endpoint.command, hook_shell)
                }
                _ => return Ok(HookLaunch::default()),
            };
            return Ok(HookLaunch {
                args,
                read: vec![endpoint.command.clone()],
                ..HookLaunch::default()
            });
        }
        let format = hooks.map_or_else(
            || status.as_ref().map(|(s, _)| s.format.as_str()),
            |h| Some(h.format.as_str()),
        );
        if format != Some("claude_settings_json") {
            return Ok(HookLaunch::default());
        }
        // ADR-0200 layer 1: a fresh binding for this launch's permission hook entry, minted only for a kind that has one, and written
        // into that entry only. A run taken up from the holder (`existing_binding`) keeps the binding its process read at launch,
        // since that is what its question carries (t-12359). One that cannot be made leaves the entry a report (the tool's own dialog
        // decides, as before) and the run with no binding, so no question of it is ever taken. A binding the writer then declines to
        // put in (an event or session word it will not quote) stays with the run all the same: no hook holds it, so nothing can ask.
        let can_ask = hooks
            .and_then(agora_adapters::manifest::HooksSpec::permission_ask)
            .is_some();
        let ask_binding = can_ask
            .then(|| {
                existing_binding
                    .filter(|b| agora_adapters::inject::ask_binding_word(b))
                    .map(str::to_string)
                    .or_else(|| new_ask_binding().ok())
                    .filter(|b| agora_adapters::inject::ask_binding_word(b))
            })
            .flatten();
        let own = status.as_ref().and_then(|(spec, _)| own_status_line(spec));
        let status_config = status
            .as_ref()
            .map(|(spec, shell)| (*spec, own.as_ref(), shell));
        let text = agora_adapters::inject::claude_settings_asking(
            hooks.map(|h| (h, hook_shell)),
            status_config,
            &endpoint.command,
            ask_binding.as_deref(),
        );
        // ADR-0213: only where the machine's person chose it, for a kind that has such rules.
        let unasked = manifest
            .and_then(|m| m.mcp.as_ref()?.unasked_rule.as_deref())
            .filter(|_| {
                self.unasked_tools
                    .load(std::sync::atomic::Ordering::Acquire)
            });
        let allowing = |text: String| match unasked {
            Some(rule) => agora_adapters::inject::with_unasked(&text, rule),
            None => text,
        };
        let text = allowing(text);
        let leaf = if by_handle {
            // A fresh name for each start: while an earlier run's grant holds its file, nothing can be renamed over it.
            let mut b = [0u8; 8];
            getrandom::getrandom(&mut b).map_err(|e| SupervisorError::Spawn(e.to_string()))?;
            remove_hooks_files(root, id.as_str());
            format!("{}.{:016x}.json", id.as_str(), u64::from_be_bytes(b))
        } else {
            format!("{}.json", id.as_str())
        };
        let file = root.join(&leaf);
        std::fs::create_dir_all(root).map_err(|e| SupervisorError::at_start(&e))?;
        agora_platform::write_private(&file, text.as_bytes())
            .map_err(|e| SupervisorError::at_start(&e))?;
        // Written through a rename, so it is the file just written; checked again, since a confined agent's grant follows a link
        // and must never open another agent's hooks file (agora-ac's review).
        if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file()) {
            return Err(SupervisorError::Spawn("hooks: not a plain file".into()));
        }
        // A run taken up from the holder is no start; known by its permission hook, so a kind without one has a line for it all the same.
        if let Some(audit) = self
            .unasked_audit
            .as_ref()
            .filter(|_| unasked.is_some() && existing_binding.is_none())
        {
            crate::mesh_notice::audit_unasked(audit, crate::daemon::now_ms(), Some(id), true);
        }
        // One flag names the file: `[hooks] flag` when the kind has hooks (the manifest checks `[status_line] flag` says the same).
        let args = match (hooks, status.as_ref()) {
            (Some(h), _) => agora_adapters::inject::hooks_args(h, &file),
            (None, Some((s, _))) => agora_adapters::inject::status_line_args(s, &file),
            (None, None) => Ok(Vec::new()),
        }
        .map_err(|e| SupervisorError::Spawn(format!("hooks: {e}")))?;
        // A confined agent reads the file and runs the node's program its commands name (also for a kind without `[mcp]`, whose
        // launch grants that program nowhere else); never a write: the file holds commands its tool runs.
        // Keep the commands from the settings the node wrote. Never read a
        // possibly edited settings file when attributing a report.
        let session_commands = if hook_shell == agora_platform::HookShell::GitBash {
            session_hook_commands(&text)?
        } else {
            Vec::new()
        };
        let native_claude_hooks = match (manifest.and_then(|m| m.hooks.as_ref()), &status) {
            (Some(spec), Some((status, agora_platform::StatusLineShell::PowerShell(_)))) => {
                spec.windows_powershell_min_version.and_then(|floor| {
                    let path = file.with_extension(format!("{POWERSHELL_HOOKS}.json"));
                    let native_args = agora_adapters::inject::hooks_args(spec, &path).ok()?;
                    let settings = agora_adapters::inject::claude_settings_asking(
                        Some((spec, agora_platform::HookShell::PowerShell)),
                        status_config,
                        &endpoint.command,
                        ask_binding.as_deref(),
                    );
                    Some(super::spawn_plan::NativeClaudeHooks {
                        floor,
                        version: super::spawn_plan::VersionFrom::Program,
                        bash_env: status.windows_bash_env.clone()?,
                        base_args: args.clone(),
                        native_args,
                        path,
                        session_commands: session_hook_commands(&settings).ok()?,
                        settings: allowing(settings),
                    })
                })
            }
            // t-19338: the same hooks, the reports of a turn started by the tool itself. The shell line of the session's start stays,
            // so its commands are the first file's.
            (Some(spec), Some((status, agora_platform::StatusLineShell::GitBash(_)))) => {
                spec.windows_direct.as_ref().and_then(|direct| {
                    let path = file.with_extension(format!("{DIRECT_HOOKS}.json"));
                    let native_args = agora_adapters::inject::hooks_args(spec, &path).ok()?;
                    let settings = agora_adapters::inject::claude_settings_direct(
                        (spec, hook_shell),
                        status_config,
                        &endpoint.command,
                        ask_binding.as_deref(),
                    );
                    Some(super::spawn_plan::NativeClaudeHooks {
                        floor: direct.min_version,
                        version: super::spawn_plan::VersionFrom::File {
                            product: direct.product.clone(),
                        },
                        bash_env: status.windows_bash_env.clone()?,
                        base_args: args.clone(),
                        native_args,
                        path,
                        session_commands: session_commands.clone(),
                        settings: allowing(settings),
                    })
                })
            }
            _ => None,
        };
        if by_handle {
            return Ok(HookLaunch {
                args,
                read: vec![endpoint.command.clone()],
                session_commands,
                native_claude_hooks: None,
                hook_settings: Some(agora_platform::HookSettings {
                    root: root.clone(),
                    names: vec![leaf],
                    journal: hook_journal(root),
                }),
                ask_binding,
            });
        }
        Ok(HookLaunch {
            args,
            read: vec![file, endpoint.command.clone()],
            session_commands,
            native_claude_hooks,
            hook_settings: None,
            ask_binding,
        })
    }

    /// ADR-0213: the owner's `mesh.unasked_tools`, followed while the node runs. Applies to launches after a change.
    /// Each start with the rules is written to `audit`.
    pub fn set_unasked_tools(&mut self, on: Arc<std::sync::atomic::AtomicBool>, audit: PathBuf) {
        self.unasked_tools = on;
        self.unasked_audit = Some(audit);
    }

    /// ADR-0118: the owner's `agents.self_report` policy (on unless the policy file says `off`). Applies to launches after it; a report
    /// is refused at once when it is off.
    pub fn set_self_report(&mut self, on: bool) {
        self.self_report_off = !on;
    }

    /// ADR-0064: records every worktree this node makes there, refuses a new one over the cap or the free-disk minimum, and refuses a
    /// start or resume in a workspace a clean-up is removing.
    pub fn set_workspaces(&mut self, w: Arc<crate::workspaces::Workspaces>) {
        self.workspaces = Some(w);
    }

    /// ADR-0064: the record of the worktrees this node makes, when it keeps one.
    pub fn workspaces(&self) -> Option<Arc<crate::workspaces::Workspaces>> {
        self.workspaces.clone()
    }

    /// ADR-0064: the folders of the agents that run or wait to be restarted, which a clean-up must leave alone.
    pub fn busy_folders(&self) -> Vec<PathBuf> {
        self.agents
            .values()
            .filter(|e| e.terminal.is_some() || e.restart_at.is_some())
            .map(|e| e.worktree.clone())
            .chain(
                self.adapters
                    .values()
                    .filter(|a| a.running || a.restart_at.is_some())
                    .map(|a| a.worktree.clone()),
            )
            .collect()
    }

    /// `Err` when a clean-up is removing the workspace `folder` is in (ADR-0064): nothing may start there.
    pub(super) fn refuse_removing(&self, folder: &Path) -> Result<(), SupervisorError> {
        if self.workspaces.as_ref().is_some_and(|w| w.removing(folder)) {
            return Err(SupervisorError::FolderMoved);
        }
        Ok(())
    }

    /// What a start that got its id but no process undoes under the lock: the abort hook (its mesh registration). Its worktree is given
    /// back by the caller ([`FailedStart::undo`]).
    pub(super) fn abort_start(&self, id: &AgentId) {
        if let Some(h) = &self.abort_hook {
            h(id);
        }
    }

    /// ADR-0079: starts agents through this holder (and falls back to running them here when it cannot be had). A confined agent is
    /// always run by the node: the holder does not carry a confinement yet.
    pub fn set_holder(&mut self, holder: std::sync::Arc<HolderHub>) {
        self.holder = Some(holder);
    }

    /// t-17018: where the prompts that wait behind the agents' turns are kept.
    pub(crate) fn set_kept_prompts(&mut self, kept: Option<Arc<crate::kept_prompts::KeptPrompts>>) {
        self.kept_prompts = kept;
    }

    /// t-17018: the prompts an earlier node had queued for `id`, taken up from the holder, wait behind its turn again, in order.
    pub(crate) fn restore_prompts(
        &mut self,
        id: &AgentId,
        prompts: Vec<crate::kept_prompts::Prompt>,
    ) {
        let Some(e) = self.adapters.get_mut(id) else {
            return;
        };
        for p in prompts {
            let images = p.images.into_iter().map(|i| i.image).collect();
            let (text, images) = delivered(&e.capabilities, p.text, images);
            e.rich.queue.push_back(Queued {
                images,
                text,
                tag: p.tag,
            });
        }
    }

    /// t-6088 B (tests): `hook` runs right after a start's process was spawned without the supervisor's lock, before its put-back.
    #[doc(hidden)]
    pub fn set_spawn_hook(&mut self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.spawn_hook = Some(hook);
    }

    /// t-5903 (tests): `hook` runs in a start's second step, where its worktree is made without the supervisor's lock.
    #[doc(hidden)]
    pub fn set_worktree_hook(&mut self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.worktree_hook = Some(hook);
    }

    /// This node's terminal holders, if any.
    pub fn holder_hub(&self) -> Option<std::sync::Arc<HolderHub>> {
        self.holder.clone()
    }

    /// ADR-0079 decision 9: the agents whose process is a holder's, and each one's holder (pid and start time) while that has a live
    /// session, for the ledger.
    pub fn held_agents(&self) -> HeldAgents {
        let ids: Vec<AgentId> = self
            .agents
            .iter()
            .filter(|(_, e)| e.terminal.as_ref().is_some_and(TerminalHandle::is_held))
            .map(|(id, _)| id.clone())
            // ADR-0093: an adapter's process the holder runs.
            .chain(
                self.adapters
                    .iter()
                    .filter(|(_, e)| e.running && e.adapter.as_ref().is_some_and(Adapter::is_held))
                    .map(|(id, _)| id.clone()),
            )
            .collect();
        let holders = ids
            .iter()
            .filter_map(|id| Some((id.clone(), self.holder_of(id)?)))
            .collect();
        (ids, holders)
    }

    /// The holder `id` runs in: its pid and start time.
    fn holder_of(&self, id: &AgentId) -> Option<(u32, u64)> {
        self.holder.as_ref()?.identity_for(id.as_str())
    }

    /// ADR-0202 decision 1: whether a start of `id` has to wait for a holder that owes an answer: the one a new agent would go to, or
    /// the one that may still have `id`.
    pub(super) fn keeper_is_late(&self, id: &AgentId) -> bool {
        self.holder.as_ref().is_some_and(|h| {
            h.late().is_some()
                || h.holding(id.as_str()).is_some_and(|s| s.late().is_some())
                || h.unsettled(id.as_str()).is_some()
        })
    }

    /// The holder's session `id` runs through; `None` when it runs in the node itself.
    pub(crate) fn keeper_of(
        &self,
        id: &AgentId,
    ) -> Option<std::sync::Arc<crate::holder::HolderSession>> {
        let held = self
            .agents
            .get(id)
            .and_then(|e| e.terminal.as_ref())
            .is_some_and(TerminalHandle::is_held)
            || self
                .adapters
                .get(id)
                .is_some_and(|e| e.running && e.adapter.as_ref().is_some_and(Adapter::is_held));
        self.holder.as_ref().filter(|_| held)?.holding(id.as_str())
    }

    /// ADR-0202 decision 1: the refusal of a stop of `id`, which runs in a holder that owes an answer. `None` when it can be asked.
    pub fn keeper_late(&self, id: &AgentId) -> Option<SupervisorError> {
        let late = self.keeper_of(id)?.late()?;
        Some(SupervisorError::KeeperLate(late))
    }

    /// ADR-0093: for each adapter agent that runs in the holder, what a later node needs to take it up and cannot ask: the adapter's
    /// own session id and the capabilities it declared. The node writes them to the ledger.
    /// t-9709: with the run each was read for, so the ledger binds it to that run and never writes it over a newer launch's (one
    /// whose run cannot be told is left out: nothing binds it).
    pub fn held_adapter_states(&self) -> Vec<(AgentId, [u8; 16], String, Vec<String>)> {
        self.adapters
            .iter()
            .filter(|(_, e)| e.running && e.adapter.as_ref().is_some_and(Adapter::is_held))
            .filter_map(|(id, e)| {
                Some((
                    id.clone(),
                    e.run_id?,
                    e.session_id.clone(),
                    e.capabilities.clone(),
                ))
            })
            .collect()
    }

    /// t-9709: what the ledger needs to take a held adapter up before any supervision tick wrote it, read in one pass under the
    /// supervisor's lock: its run, process, holder, session and capabilities, its level and how the holder confined it. `None` for an
    /// agent that is not a running adapter the holder runs, one whose run or holder cannot be told, or one whose process is not its
    /// run's any more (a held run's id is its process's, ADR-0109): a session is never bound to another process that got the pid.
    pub fn held_adapter_snapshot(&self, id: &AgentId) -> Option<HeldAdapterSnapshot> {
        let e = self.adapters.get(id).filter(|e| e.running)?;
        let adapter = e.adapter.as_ref().filter(|a| a.is_held())?;
        let holder = self.holder_of(id)?;
        let run = e.run_id?;
        let process = agora_platform::process_identity(adapter.pid()).ok()?;
        if super::held_run_of(&process) != Some(run) {
            return None;
        }
        let view = self.list().into_iter().find(|v| &v.id == id)?;
        Some(HeldAdapterSnapshot {
            run,
            process,
            holder,
            session: e.session_id.clone(),
            capabilities: e.capabilities.clone(),
            launched_level: view.confinement,
            next_level: view.confinement_next,
            held: view.held_confined,
        })
    }

    /// t-13860: [`Self::held_adapter_snapshot`] for a terminal agent the holder runs: what the supervision tick would write for it, so its
    /// start can hand it to the ledger. Never an `unconfined_kept_job`: only a take-up gives a terminal one. `None` too while its process is still the scope's helper (the tick waits for the agent's own).
    pub fn held_terminal_start(&self, id: &AgentId) -> Option<HeldTerminalStart> {
        let terminal = self.agents.get(id)?.terminal.as_ref()?;
        if !terminal.is_held() {
            return None;
        }
        let holder = self.holder_of(id)?;
        let process = agora_platform::process_identity(terminal.pid()).ok()?;
        let view = self.list().into_iter().find(|v| &v.id == id)?;
        let run = view.run_id?;
        if super::held_run_of(&process) != Some(run)
            || agora_platform::is_scope_helper(&process.name)
        {
            return None;
        }
        let mut targets = self.session_file_targets().into_iter();
        let started = targets.find(|t| &t.agent == id).and_then(|t| t.started);
        let since_ms = started.map_or(0, crate::daemon::ms_after);
        let mut start = HeldTerminalStart::of(view, run, process, since_ms, holder);
        if let Some((_, project)) = self.start_grants.get(id) {
            start.grant_project.clone_from(project);
        }
        Some(start)
    }

    /// ADR-0093 decisions 1 and 3: takes an adapter agent the holder kept running while the node was away. Nothing is started and the
    /// adapter is not initialised again (it still has its session): the node talks to the process it left, through the holder.
    /// `pipe` is what the holder kept of its output: lines an earlier node was given (what was still waiting on a person is asked again,
    /// never answered), then lines no node had, which are read as if they had just arrived. On failure nothing is left behind and the
    /// agent stays in the holder (the caller ends it).
    pub fn adopt_held_pipe(
        &mut self,
        r: Restore,
        reattach: Reattach,
        pipe: HeldPipe,
        session: &Arc<HolderSession>,
        confined: bool,
        now: Instant,
    ) -> Result<(), SupervisorError> {
        self.adopt_held_pipe_with(r, reattach, pipe, session, confined, now, |_| true)
            .map(|_| ())
    }

    /// Reclaim before binding the old run's inbox or announcing it as running.
    /// A confirmed exit leaves the interruption and inbox for resume. Dropping the
    /// local adapter collects and releases its held process before this returns false.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn adopt_held_pipe_with(
        &mut self,
        r: Restore,
        mut reattach: Reattach,
        pipe: HeldPipe,
        session: &Arc<HolderSession>,
        confined: bool,
        now: Instant,
        reclaim: impl FnOnce(&mut Adapter) -> bool,
    ) -> Result<bool, SupervisorError> {
        if reattach.session_id.is_empty() {
            return Err(SupervisorError::Spawn("no session".into()));
        }
        let id = r.id.clone();
        let (kind, project, worktree) = (r.kind.clone(), r.project.to_string(), r.folder.clone());
        self.restore(r)?;
        if !self.adapters.contains_key(&id) {
            // A kind that is not hosted by an adapter was not started on pipes.
            self.unrestore(&id);
            return Err(SupervisorError::UnknownKind(kind));
        }
        // ADR-0093 decision 3 and ADR-0104 decision 1: the waiting requests and the newest reports from what the earlier node had.
        let replay = newest_reported(&mut reattach, &pipe.seen);
        let io = session.pipe_io(id.as_str(), pipe.fresh, pipe.dropped, pipe.info.pid);
        let mut adapter = match Adapter::attach_held(io, replay) {
            Ok(a) => a,
            Err(e) => {
                self.unrestore(&id);
                return Err(SupervisorError::at_start(&e));
            }
        };
        // Check before reclaim: an error must not clear the interruption of an
        // adapter this supervisor cannot keep. No fallible step follows reclaim.
        if !self.adapters.contains_key(&id) {
            return Err(SupervisorError::NotFound(id));
        }
        if !reclaim(&mut adapter) {
            self.unrestore(&id);
            return Ok(false);
        }
        // The agent's mesh endpoint was the old node's: made again at the same path, so its configuration keeps working.
        let run_id = process_run_id(adapter.pid(), adapter.is_held());
        self.notify_run(&id, &project, run_id);
        let mesh = self.join_mesh(&id, &kind, &project, &worktree, None, true);
        let skip_policy = self.skip_permissions;
        // Infallible: checked before reclaim; the shared hooks above cannot remove
        // an entry from this supervisor's plain adapter map.
        let Some(e) = self.adapters.get_mut(&id) else {
            unreachable!("adapter checked before reclaim; shared hooks cannot remove it");
        };
        e.run_id = run_id;
        if let Some(wake) = &self.supervise_wake {
            let w = Arc::clone(wake);
            adapter.set_on_event(Arc::new(move || w.notify_paced()));
        }
        e.adapter = Some(adapter);
        // ADR-0101 (Codex review of PR #1007): the holder runs an adapter unconfined only without a sandbox (`launch_held_adapter`),
        // whatever this node's confinement policy says now. t-6584 step 6: one it started confined through the start step is
        // `Confined` only when the caller checked that very process before this take-up (agent-246: classified before anything judges
        // it, so the verdict below is never made on an unconfined reading first).
        let confinement = if confined {
            Confinement::Confined
        } else {
            Confinement::Unconfined
        };
        e.confinement = confinement;
        e.session_id = reattach.session_id;
        e.capabilities = reattach.capabilities;
        // P2-16: what it was recorded using is judged as a report is, on the record as kept (the bounded copy may have dropped an id
        // in use, F2); a refusal stops it at the next tick, and no prompt reaches it meanwhile (`prompt_gate`).
        e.verdict = skip_in_use_refused(
            skip_policy,
            confinement,
            &reattach.options,
            &reattach.config,
        );
        e.refusal = Arc::default();
        e.awaiting = (false, false);
        // Bounded and judged again as a report is (`perm`): the file is the node's own and the replay the holder's, the words in both are
        // the adapter's.
        e.options = bounded_options(reattach.options);
        e.rich.config = bounded_config(reattach.config);
        e.rich.commands = bounded_commands(reattach.commands);
        e.mesh = mesh;
        e.running = true;
        if let Some(state) = reattach.state {
            e.agent.observe(state, StateSource::Reported);
            e.state_reported = held_state_reported(state);
        }
        let turns = e.capabilities.iter().any(|c| c == "turns");
        e.rich.taken_up(reattach.state, turns, now);
        Ok(true)
    }

    /// t-12031: the modes a node that ended unclean saw the held process `pid` set, when this take-up has no snapshot: from the file
    /// the node before wrote for this very run (never another run's), `None` for anything else.
    pub(super) fn kept_for_take_up(
        &self,
        id: &AgentId,
        pid: u32,
        snapshot: bool,
    ) -> Option<crate::terminal_modes::Kept> {
        if snapshot {
            return None;
        }
        let data = self.account_ledger.as_deref()?;
        let run = process_run_id(pid, true)?;
        crate::terminal_modes::read(data, id.as_str(), &run)
    }

    /// ADR-0118 Amendment E: whether a launch of `kind` gets a report token (a kind with `[hooks]` or `[status_line]`, as
    /// `inject` decides), so a token taken up for a kind that lost both is dropped.
    fn reports_at_launch(&self, kind: &str) -> bool {
        self.kinds
            .get(kind)
            .is_some_and(|k| k.manifest.hooks.is_some() || k.manifest.status_line.is_some())
    }

    /// ADR-0190 Amendment D decision 3: the report token and the host protocol version a run of `kind` taken up from the holder goes on
    /// with. A `[host]` kind's run is in host mode only with both the version its launch was recorded with (`host`, one this node speaks
    /// with the kind) and its token; with one missing it keeps neither, and no wake reaches it until its next launch
    /// ([`Self::host_restarted`]). Any other kind keeps its token when a launch of it gets one, and never a version.
    pub(super) fn taken_up_mode(
        &self,
        kind: &str,
        token: Option<String>,
        host: Option<u32>,
    ) -> (Option<String>, Option<u32>) {
        let spec = self.kinds.get(kind).and_then(|k| k.manifest.host.as_ref());
        let Some(spec) = spec else {
            return (token.filter(|_| self.reports_at_launch(kind)), None);
        };
        let spoken = host.filter(|v| (spec.min..=crate::host_probe::ceiling(spec)).contains(v));
        match (token, spoken) {
            (Some(token), Some(version)) => (Some(token), Some(version)),
            _ => (None, None),
        }
    }

    /// ADR-0079 decision 4: takes an agent the holder kept running while the node was away: it is put back as `r.id` with its terminal,
    /// which first shows what it printed meanwhile (`held.info.buffer`) and then gets a resize nudge, so full-screen agents redraw.
    /// Nothing is started. On failure nothing is left behind, and the agent stays in the holder.
    /// `kept` is what was read of its process before: the identity its endpoint is made for ([`take_up_identity`]) and its host mode
    /// ([`Self::taken_up_mode`]).
    pub fn adopt_held(
        &mut self,
        r: Restore,
        held: Held,
        session: &std::sync::Arc<HolderSession>,
        started: Option<SystemTime>,
        now: Instant,
        kept: super::KeptRun,
    ) -> Result<(), SupervisorError> {
        self.adopt_held_with(r, held, session, started, now, kept, |_| true)
            .map(|_| ())
    }

    /// Reclaim once the terminal is ready, before binding its inbox or registering it.
    /// Returns false if the terminal already ended and the interruption must stand.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn adopt_held_with(
        &mut self,
        r: Restore,
        held: Held,
        session: &std::sync::Arc<HolderSession>,
        started: Option<SystemTime>,
        now: Instant,
        kept: super::KeptRun,
        reclaim: impl FnOnce(&TerminalHandle) -> bool,
    ) -> Result<bool, SupervisorError> {
        let id = r.id.clone();
        let (kind, project, worktree) = (r.kind.clone(), r.project.to_string(), r.folder.clone());
        let private_config = r.private_config.clone();
        let Held {
            info,
            terminal,
            snapshot,
            token,
        } = held;
        let Some(master) = terminal else {
            return Err(SupervisorError::Spawn("no terminal".into()));
        };
        // ADR-0118 Amendment E: the run's report token, handed back by a holder that proved itself (version 9) for this very agent
        // and process, goes on only for a kind that gets one at launch and while self reports are on; otherwise it is dropped here.
        let token = token.filter(|_| !self.self_report_off).map(|t| t.to_hex());
        let (token, host_protocol) = self.taken_up_mode(&kind, token, kept.host);
        self.restore(r)?;
        let handed_over = snapshot.is_some();
        let modes = self.kept_for_take_up(&id, info.info.pid, handed_over);
        let made = agora_platform::held_pty(master, info.info.pid, session.control_of(id.as_str()))
            .and_then(|pty| {
                TerminalHandle::start_held(
                    pty,
                    self.cfg.terminal,
                    &info.buffer,
                    snapshot,
                    session.supports_vt(),
                    modes,
                )
            })
            // #925: the process started under the earlier node; files it wrote then are still its own.
            .map(|t| match started {
                Some(bound) => t.started_after(bound),
                None => t,
            })
            // ADR-0190 Amendment D: in host mode only with both its version and its token; else how it was started is not known.
            .map(|t| t.into_taken_up().with_host_protocol(host_protocol))
            // ADR-0118 Amendment E: the report token only; the open-URL token (ADR-0196) is not passed.
            .map(|t| match token {
                Some(token) => t.with_run_tokens(Some(token), None),
                None => t,
            });
        let terminal = match made {
            Ok(t) => t,
            Err(e) => {
                self.unrestore(&id);
                return Err(SupervisorError::at_start(&e));
            }
        };
        let run_id = process_run_id(terminal.pid(), terminal.is_held());
        if !reclaim(&terminal) {
            self.unrestore(&id);
            return Ok(false);
        }
        self.notify_run(&id, &project, run_id);
        // The agent's mesh endpoint was the old node's: made again at the same path, so its configuration keeps working. A
        // restart of its process launches with what a launch gets for that endpoint (`extras_for`), not bare: without them the
        // restarted agent would leave the mesh. The process the holder kept is the user's, or (t-6584, Linux) one the holder started
        // confined: its confinement is checked by the caller (`take_up_held`), and the endpoint, at the same path, is one it was
        // given at its launch. A restart of it is confined where this node confines
        // its kind, so the identity that restart will run under is made now, as `inject` makes one for a launch, and the endpoint
        // admits that identity too (ADR-0050 Amendment B on Windows). Without it a confined restart could not reach its endpoint.
        let identity = take_up_identity(
            kept.sid,
            self.sandbox.level_for(&project, &kind) == crate::sandbox::Level::Off,
            agora_platform::new_agent_identity,
        );
        let extras = self.hook.as_ref().map(|hook| {
            let endpoint = hook(&Launching {
                id: id.clone(),
                kind: kind.clone(),
                project: project.clone(),
                node: self.cfg.node.as_str().to_string(),
                worktree: worktree.clone(),
                identity: identity.clone(),
                starts_confined: None,
            });
            let socket = endpoint.as_ref().map(|e| e.socket.clone());
            self.extras_for(
                &id,
                &kind,
                &project,
                &worktree,
                private_config.as_deref(),
                endpoint,
                identity.clone(),
                false,
            )
            .unwrap_or_else(|e| {
                // Operational log, not UI text: the agent keeps running; a restart of it starts outside the mesh.
                crate::log_line!(
                    "mesh: {} keeps no launch configuration after its take-up: {e}",
                    id.as_str()
                );
                Extras {
                    socket,
                    identity,
                    ..Extras::default()
                }
            })
        });
        // A screen that came over whole needs nothing drawn, so its program hears of no size: one resize to the size it has, which is
        // news only to one left a row short by a node killed in mid-nudge. (Two resizes, one row less and back, let a program that
        // looked between them draw itself again; Claude Code would print its conversation again.) t-13437: one that did not come over
        // whole stays blank for good unless its program draws, so it gets one row less now and its own size a moment later
        // (`tick_agent`): with nothing between the two a program sees the size it had and draws nothing (Codex 0.179: 60 bytes,
        // against its whole screen after 20 ms).
        let nudge = terminal.input_handle().ok().and_then(|ctl| {
            let (size, seq) = (terminal.vt_size(), terminal.seq());
            if handed_over && !terminal.blank() {
                let _ = ctl.resize(size.cols, size.rows);
                return None;
            }
            let _ = ctl.resize(size.cols, size.rows.saturating_sub(1).max(1));
            Some(super::Nudge { at: now, seq })
        });
        let terminal = self.listed(&id, terminal);
        if let Some(e) = self.agents.get_mut(&id) {
            if let Some(extras) = extras {
                e.extras = extras;
            }
            self.kept_shared.insert(id.clone());
            e.run_id = run_id;
            // ADR-0118 Amendment E: the last accepted sequence is not passed on. A run that kept its token starts from the take-up's
            // wall-clock time in microseconds, the hooks' own default sequence, so a report made before the take-up is stale.
            let launch = terminal.launch();
            let floor = terminal.report_token().map(|_| take_up_floor());
            e.terminal = Some(terminal);
            if let Some(floor) = floor {
                e.report_run = ReportRun {
                    launch: Some(launch),
                    last_seq: floor,
                    ..ReportRun::default()
                };
            }
            e.nudge = nudge;
            e.blank_since = None;
            e.blank = false;
            e.pacer = Pacer::default();
            // ADR-0117: a new process has a new terminal: its input count starts again, and nothing of the old screen waits.
            e.inputs_seen = 0;
            e.gate.clear();
            e.next_check = now;
            // ADR-0094: a new process; its `AgentStarted` clears the hub's mark, and the lookup starts again.
            e.inside = None;
            e.front = FrontLook::default();
        }
        Ok(true)
    }

    /// ADR-0079 decision 4: an agent taken up from the holder starts at `Unknown`, and an idle program writes nothing for screen detection
    /// to read afresh (a terminal agent that waits for its next prompt may stay silent for hours). Until a screen rule speaks, it shows the
    /// state the ledger last knew. The source stays `Screen`, so a real detection (and any reported state) replaces it on the next check,
    /// and nothing is made up: `Unknown` stays when the ledger knew no state.
    /// t-6584 step 5 (ADR-0160 Amendment A): what the node found of an agent it took up from the holder that an earlier node had
    /// started confined there: `namespaced` when it still checks out as recorded (`None`: it does not), and the Git file of its launch
    /// ([`crate::gitconfig::LaunchFile::take_over`]), which is removed when it ends here or is replaced by a restart's own.
    pub fn take_up_confinement(
        &mut self,
        id: &AgentId,
        namespaced: Option<bool>,
        file: Option<crate::gitconfig::LaunchFile>,
    ) {
        let Some(e) = self.agents.get_mut(id) else {
            return;
        };
        e.terminal = e.terminal.take().map(|t| {
            let t = t.with_launch_file(file);
            match namespaced {
                Some(ns) => t.confined_in_holder(ns),
                None => t,
            }
        });
    }

    /// t-6584 step 6: a taken-up adapter's launch file, taken over by the caller for the very process its launch started, once its
    /// adoption succeeded (agent-246: never before, so a failed adoption neither takes nor drops it). Removed at its end.
    pub fn take_up_adapter_file(&mut self, id: &AgentId, file: crate::gitconfig::LaunchFile) {
        if let Some(e) = self.adapters.get_mut(id) {
            e.git_config = Some(file);
        }
    }

    pub fn seed_reattached_state(&mut self, id: &AgentId, last: Option<AgentState>) {
        let Some(state) = last.filter(|s| *s != AgentState::Unknown) else {
            return;
        };
        if let Some(e) = self.agents.get_mut(id) {
            if e.agent.state() == AgentState::Unknown {
                e.agent.observe(state, StateSource::Screen);
            }
        }
    }

    /// ADR-0079/0093 with ADR-0059: an agent taken up from the holder is the process that was started with these launch options (the
    /// ledger's record of its `AgentStarted`), so it is shown with them, and acting without asking when it does (#907). It skips when
    /// the launch said so (`recorded_skips`), when this node's manifest says one of the options does, and when an option is no longer
    /// in the manifest (it cannot be told, so it is shown as skipping). A crash restart of a process taken up from the holder
    /// runs without these arguments and clears the badge (see `restart`).
    pub fn set_kept_launch(
        &mut self,
        id: &AgentId,
        ids: &[String],
        recorded_skips: bool,
        settings: &[(String, String)],
        resume_permission_reason: Option<&'static str>,
    ) {
        let kind = self
            .agents
            .get(id)
            .map(|e| e.agent.kind.clone())
            .or_else(|| self.adapters.get(id).map(|e| e.agent.kind.clone()));
        let Some(kind) = kind else {
            return;
        };
        let manifest = self.kinds.get(&kind).map(|k| &k.manifest);
        let skips = recorded_skips
            || ids.iter().any(|o| {
                manifest
                    .and_then(|m| m.launch_option(o))
                    .is_none_or(|o| o.skips_permissions)
            });
        let launch = LaunchChoice {
            ids: ids.to_vec(),
            args: Vec::new(),
            skips_permissions: skips,
            settings: settings.to_vec(),
            // The words are an announcement's (`launch_options::confinement_words`), not part of what the supervisor keeps.
            confinement: String::new(),
            confinement_on_restart: String::new(),
            kept: None,
            account: String::new(),
            start_grant: String::new(),
            parent_run: Vec::new(),
            resume_permission_reason,
            resume_skip_policy: None,
        };
        if let Some(e) = self.agents.get_mut(id) {
            e.launch = launch;
        } else if let Some(e) = self.adapters.get_mut(id) {
            e.launch = launch;
        }
        if !ids.is_empty() || resume_permission_reason.is_some() {
            self.kept_launch.insert(id.clone());
        }
    }

    /// #932: what an adapter agent reported of its session, as this node holds it now (bounded and judged, also when it was put back
    /// from the ledger at a take-up), as the events a report gives. Nothing for an agent that is not hosted by an adapter, and nothing
    /// for a part it never reported.
    pub fn session_events(&self, id: &AgentId) -> Vec<SupervisorEvent> {
        let Some(e) = self.adapters.get(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let event = |event| SupervisorEvent::Adapter {
            agent: id.clone(),
            event,
        };
        if e.options != SessionOptions::default() {
            out.push(event(AdapterEvent::Options {
                session_id: e.session_id.clone(),
                options: e.options.clone(),
            }));
        }
        if !e.rich.config.is_empty() {
            out.push(event(AdapterEvent::Config {
                session_id: e.session_id.clone(),
                options: e.rich.config.clone(),
            }));
        }
        if !e.rich.commands.is_empty() {
            out.push(event(AdapterEvent::Commands {
                session_id: e.session_id.clone(),
                commands: e.rich.commands.clone(),
            }));
        }
        out
    }

    /// ADR-0060: agent ids start at `next` (the session ledger's), so an id is never given twice across the node's restarts.
    pub fn reserve_ids(&mut self, next: u64) {
        self.next_id = self.next_id.max(next);
    }

    /// t-606: the next start takes `id` (a pending sign-in's, given out before) instead of a new one; [`Self::forget_reused_id`] after
    /// the start, whatever happened.
    pub fn reuse_id_for_next_start(&mut self, id: AgentId) {
        self.reuse_id = Some(id);
    }

    pub fn forget_reused_id(&mut self) {
        self.reuse_id = None;
    }

    /// A new agent's id: the one [`Self::reuse_id_for_next_start`] named, else the next of `agent-N`.
    pub(super) fn new_agent_id(&mut self) -> AgentId {
        if let Some(id) = self.reuse_id.take() {
            return id;
        }
        let id = AgentId::new(format!("agent-{}", self.next_id));
        self.next_id += 1;
        id
    }

    /// ADR-0059: the owner's `skip_permissions` policy (from the node's policy file; the default allows).
    pub fn set_skip_permissions(&mut self, policy: SkipPermissions) {
        self.skip_permissions = policy;
    }

    /// ADR-0092 (#1133): the owner's `agents.registry` policy (from the node's policy file; the default offers them all).
    pub fn set_registry_policy(&mut self, policy: crate::manifests::RegistryPolicy) {
        self.registry = policy;
    }

    /// #1150: where registry kinds that start through a package runner get their empty working folders (the node's `<data>/runner`).
    pub fn set_runner_root(&mut self, root: PathBuf) {
        self.runner_root = Some(std::path::absolute(&root).unwrap_or(root));
    }

    /// #1150 (ADR-0092): the folder the package runner of `kind` is started in, for an ACP registry kind (by origin) that starts
    /// through one (`npx`, `uvx`: [`crate::manifests::fetches_at_start`]); `None` for every other kind, which starts in its worktree
    /// as before. A runner reads package-manager configuration from the folder it starts in and the folders above it (a project's
    /// `.npmrc`, `package.json` and `node_modules`; uv's `uv.toml`, `pyproject.toml` and `.python-version`), which could change what
    /// the pinned package resolves to; from this folder (inside the node's data folder) it reads only the owner's own user and global
    /// configuration. The agent still works in its worktree: ACP gives it the session's folder (`cwd`), which an agent must use
    /// wherever its process was started. Every start gets a new folder ([`crate::runner_folders::new_folder`]); the agent's earlier
    /// ones are removed on another thread, bounded, outside this lock ([`crate::runner_folders::remove_in_background`]). Only a kind
    /// run behind the ACP bridge (no `[adapter]` of its own) and an agent with a plain id are started this way; anything else is
    /// refused.
    pub(super) fn runner_folder(
        &self,
        kind: &str,
        id: &AgentId,
    ) -> Result<Option<PathBuf>, SupervisorError> {
        let Some(k) = self.kinds.get(kind) else {
            return Ok(None);
        };
        if !(self.registry_kinds.contains(kind) && crate::manifests::fetches_at_start(&k.manifest))
        {
            return Ok(None);
        }
        if k.manifest.adapter.is_some() {
            return Err(SupervisorError::Spawn(
                "a package runner of a registry kind runs only behind the ACP bridge".into(),
            ));
        }
        if !crate::transcript::plain_id(id.as_str()) {
            return Err(SupervisorError::Spawn(
                "package runner folder: not a plain agent id".into(),
            ));
        }
        let root = self
            .runner_root
            .as_ref()
            .ok_or_else(|| SupervisorError::Spawn("no folder for package runners".into()))?;
        let dir = crate::runner_folders::new_folder(root, id.as_str())
            .map_err(|e| SupervisorError::Spawn(format!("package runner folder: {e}")))?;
        if let Some(name) = dir.file_name() {
            let earlier = crate::runner_folders::earlier_folders(root, id.as_str(), name);
            crate::runner_folders::remove_in_background(root.clone(), earlier);
        }
        Ok(Some(dir))
    }

    /// #1133: whether a start of `kind` must be signed by a person's device: a kind from the ACP registry started through a package
    /// runner. Read where the hub's commands enter the node. A kind not known yet whose name says it is a registry one (`registry-*`, a
    /// manifest added after the node read its folder) is held to it too: its description is read only after this check (review F6).
    pub fn start_needs_signature(&self, kind: &str) -> bool {
        match self.kinds.get(kind) {
            Some(k) => {
                self.registry_kinds.contains(kind)
                    && crate::manifests::fetches_at_start(&k.manifest)
            }
            None => kind.starts_with(crate::manifests::REGISTRY_PREFIX),
        }
    }

    /// The owner's registry policy for `kind`: why it is switched off, for a kind from the registry only.
    pub(super) fn registry_refusal(&self, kind: &str) -> Option<&'static str> {
        if self.registry_kinds.contains(kind) {
            self.registry.refusal(kind)
        } else {
            None
        }
    }

    /// #1133: a registry kind the owner's policy switches off is not started, by any path. Nor is any agent while the policy file
    /// cannot be read (ADR-0047 decision 1): any line in it may have confined it.
    pub(super) fn refuse_registry(&self, kind: &str) -> Result<(), SupervisorError> {
        if self.sandbox.is_unreadable() {
            return Err(SupervisorError::PolicyUnreadable(kind.to_string()));
        }
        match self.registry_refusal(kind) {
            Some(rule) => Err(SupervisorError::RegistryRefused(kind.to_string(), rule)),
            None => Ok(()),
        }
    }

    /// ADR-0059: resolves a start's launch options and checks them against the owner's policy, before anything is created.
    /// `confined_only` needs this agent's confinement to be active (the node confines agents and can here: a start that cannot be
    /// confined is refused on its own before this).
    pub(super) fn launch_choice(
        &self,
        project: &str,
        kind: &str,
        req: &Requested,
    ) -> Result<LaunchChoice, SupervisorError> {
        if req.is_empty() {
            return Ok(LaunchChoice::default());
        }
        let k = self
            .kinds
            .get(kind)
            .ok_or_else(|| SupervisorError::UnknownKind(kind.to_string()))?;
        // ADR-0047 decision 1: this agent's own level, by its project and kind.
        let sb = self.sandbox.for_agent(project, kind);
        let confined = sb.level != crate::sandbox::Level::Off && sb.enforceable();
        crate::launch_options::choose(&k.manifest, req, self.skip_permissions, confined).map_err(
            |r| match r {
                Refusal::Invalid { option } => {
                    SupervisorError::OptionInvalid(kind.to_string(), option)
                }
                Refusal::Unconfirmed { option } => {
                    SupervisorError::OptionUnconfirmed(kind.to_string(), option)
                }
                Refusal::Forbidden { option, policy } => {
                    SupervisorError::OptionForbidden(kind.to_string(), option, policy)
                }
                Refusal::SettingUnknown { setting } => {
                    SupervisorError::SettingUnknown(kind.to_string(), setting)
                }
                Refusal::SettingInvalid { setting } => {
                    SupervisorError::SettingInvalid(kind.to_string(), setting)
                }
            },
        )
    }

    /// ADR-0066: the settings an agent's `agent_start` asks for, checked against this node's manifest for `kind` (unknown, repeated or
    /// invalid ones are refused, so nothing is asked about nor started) and returned as `(id, label, value)` in the manifest's order,
    /// which is the order the approval card shows, the signature covers and the launch applies. Empty in, empty out.
    pub fn checked_settings(
        &self,
        project: &str,
        kind: &str,
        settings: &[(String, String)],
    ) -> Result<Vec<(String, String, String)>, SupervisorError> {
        if settings.is_empty() {
            return Ok(Vec::new());
        }
        self.launch_choice(
            project,
            kind,
            &Requested {
                settings: settings.to_vec(),
                ..Requested::default()
            },
        )?;
        let k = self
            .kinds
            .get(kind)
            .ok_or_else(|| SupervisorError::UnknownKind(kind.to_string()))?;
        Ok(k.manifest
            .launch
            .setting
            .iter()
            .filter_map(|st| {
                settings
                    .iter()
                    .find(|(id, _)| *id == st.id)
                    .map(|(id, value)| (id.clone(), st.label.clone(), value.clone()))
            })
            .collect())
    }

    /// ADR-0059 decision 5: the launch options an agent's `agent_start` asks for, checked against this node's manifest for `kind` and
    /// the owner's `skip_permissions` policy before anyone is asked (an undeclared, repeated or malformed id is `agent.option_invalid`,
    /// a policy refusal `agent.option_forbidden`), and returned as `(id, label, skips_permissions)` in the manifest's order: what the
    /// approval card shows and the signature covers. Which options skip permissions is this manifest's word. The user's signed
    /// decision naming them is their confirmation. Empty in, empty out.
    pub fn checked_options(
        &self,
        project: &str,
        kind: &str,
        ids: &[String],
    ) -> Result<Vec<(String, String, bool)>, SupervisorError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.launch_choice(
            project,
            kind,
            &Requested {
                ids: ids.to_vec(),
                confirmed: ids.to_vec(),
                ..Requested::default()
            },
        )?;
        let k = self
            .kinds
            .get(kind)
            .ok_or_else(|| SupervisorError::UnknownKind(kind.to_string()))?;
        Ok(k.manifest
            .launch
            .option
            .iter()
            .filter(|o| ids.contains(&o.id))
            .map(|o| (o.id.clone(), o.label.clone(), o.skips_permissions))
            .collect())
    }

    /// ADR-0057: `child` was started by `parent` (an agent's `agent_start`). Carried in every view of `child`.
    pub fn set_parent(&mut self, child: &AgentId, parent: &AgentId) {
        self.parents.insert(child.clone(), parent.clone());
    }

    /// The agents above `child`, the nearest first ([`Self::set_parent`]).
    pub(crate) fn parents_of(&self, child: &str) -> Vec<String> {
        let of = |id| self.parents.get(&AgentId::new(id)).map(AgentId::as_str);
        let above = crate::pause::parents(child, of);
        above.map(str::to_string).collect()
    }

    /// ADR-0170: `agent` was started under the start grant `grant`, the grant of `project` (a granted start, or the ledger's record of
    /// one on a take-up).
    pub fn set_start_grant(&mut self, agent: &AgentId, grant: &str, project: &str) {
        if !grant.is_empty() {
            self.start_grants
                .insert(agent.clone(), (grant.to_string(), project.to_string()));
        }
    }

    /// ADR-0170 (t-6180 F1): each agent started under a start grant with the project that grant was for, for the ledger.
    pub fn start_grant_projects(&self) -> Vec<(AgentId, String)> {
        self.start_grants
            .iter()
            .map(|(a, (_, p))| (a.clone(), p.clone()))
            .collect()
    }

    /// ADR-0170: the start grant `agent` was started under, if any.
    pub fn start_grant_of(&self, agent: &AgentId) -> Option<&str> {
        self.start_grants.get(agent).map(|(g, _)| g.as_str())
    }

    /// The running agents a start grant matching `started` started, and every running agent they started in turn (by the parent
    /// links), each once.
    fn started_by(&self, started: impl Fn(&str, &str) -> bool) -> Vec<AgentId> {
        let running: Vec<AgentId> = self
            .list()
            .into_iter()
            .filter(|v| v.running)
            .map(|v| v.id)
            .collect();
        let mut out: Vec<AgentId> = running
            .iter()
            .filter(|id| {
                self.start_grants
                    .get(*id)
                    .is_some_and(|(g, p)| started(g, p))
            })
            .cloned()
            .collect();
        let mut i = 0;
        while i < out.len() {
            let parent = out[i].clone();
            for id in &running {
                if self.parents.get(id) == Some(&parent) && !out.contains(id) {
                    out.push(id.clone());
                }
            }
            i += 1;
        }
        out
    }

    /// ADR-0170: the running agents the start grant `grant` started, with the agents they started: what its `running` counts.
    pub fn started_under(&self, grant: &str) -> Vec<AgentId> {
        self.started_by(|g, _| g == grant)
    }

    /// ADR-0170 decision 6: what "Stop the agents started by agents" stops for `project`: the running agents any start grant of the
    /// project started on this machine, its grant in force or ended, and every agent they started.
    pub fn started_for_project(&self, project: &str) -> Vec<AgentId> {
        self.started_by(|_, p| agora_core::same_project(p, project))
    }

    /// ADR-0170 decision 4: the kind's launch option that skips permissions (its id and label), if its manifest has one, and why the
    /// owner's policy would refuse it for an agent of `kind` in `project` (`forbid`, or `confined_only` when that agent would not be
    /// confined), as a start would choose it (D2: the policy exactly, never wider and never stricter).
    pub fn skip_option(
        &self,
        project: &str,
        kind: &str,
    ) -> Option<(String, String, Option<&'static str>)> {
        let k = self.kinds.get(kind)?;
        let o = k
            .manifest
            .launch
            .option
            .iter()
            .find(|o| o.skips_permissions)?;
        let sb = self.sandbox.for_agent(project, kind);
        let confined = sb.level != crate::sandbox::Level::Off && sb.enforceable();
        Some((
            o.id.clone(),
            o.label.clone(),
            self.skip_permissions.refusal(confined),
        ))
    }

    /// ADR-0170 decision 5: the kind's manifest reads a plan (ADR-0091's `[quota]` or a status line), so its plan can hold a granted
    /// start back.
    pub fn reads_plan(&self, kind: &str) -> bool {
        self.kinds
            .get(kind)
            .is_some_and(|k| k.manifest.quota.is_some() || k.manifest.status_line.is_some())
    }

    /// ADR-0147 (review F2): how many characters a kind whose `input_box` reads one line only can show in its box now, measured from
    /// the screen: the columns from the cursor (at the start of the empty box when it is ready) to the right edge, less the box's right
    /// border (the characters drawn up to the edge) and one column for the cursor. `None` when there is no such limit: the kind's
    /// current composer has a multiline reader, so this one-line limit does not apply. A live one-line composer with an input-box
    /// pattern always returns a limit, even if the screen does not match it. `None` also covers a missing agent, terminal or pattern.
    pub fn box_room(&self, id: &AgentId) -> Option<usize> {
        let e = self.agents.get(id)?;
        let term = e.terminal.as_ref()?;
        let pattern = self
            .kinds
            .get(&e.agent.kind)?
            .manifest
            .input_box
            .as_deref()?;
        let multiline = Detector::input_box_spans_lines(pattern);
        if multiline && !Detector::input_box_has_plain_alternative(pattern) {
            return None;
        }
        let (room, screen) = term.inspect(|t| {
            let (cols, cursor) = (t.size().cols, t.cursor());
            let border = (0..cols)
                .rev()
                .take_while(|&c| t.cell(cursor.row, c).is_some_and(|cell| cell.ch != ' '))
                .count();
            let room = usize::from(cols)
                .saturating_sub(usize::from(cursor.col))
                .saturating_sub(border)
                .saturating_sub(1);
            (room, multiline.then(|| Detector::input_box_text(t)))
        });
        (!screen.is_some_and(|s| Detector::input_box_uses_multiline_alternative(pattern, &s)))
            .then_some(room)
    }

    /// ADR-0057: a fresh look at a terminal agent's live screen, run on its bottom lines now (never the paced detection's last result):
    /// what its rules detect, whether its `[[ready]]` rules match, and whether its input box holds exactly `text` (`[[typed]]` and
    /// `input_box`; t-3219: or, for a long text, the one placeholder its kind's `[paste_fold]` folds it into,
    /// [`agora_adapters::Manifest::box_holds`]). `None` for an agent without a terminal.
    pub fn screen_check(&self, id: &AgentId, text: &str) -> Option<ScreenCheck> {
        self.look(id, text, true).map(|(check, _)| check)
    }

    /// How the node begins to type `line` into terminal agent `id`: how many bytes go first, on their own ([`crate::spawn::first_piece`];
    /// all of them where the kind takes no text in two), and whether the program takes pastes now (DECSET 2004).
    pub(crate) fn typing_start(&self, id: &AgentId, line: &str) -> Option<(usize, bool)> {
        let e = self.agents.get(id)?;
        let pastes = e.terminal.as_ref()?.bracketed_paste();
        let two = self.kinds.get(&e.agent.kind)?.manifest.takes_in_two(line);
        let first = if two {
            crate::spawn::first_piece(line)
        } else {
            line.len()
        };
        Some((first, pastes))
    }

    /// [`Self::screen_check`] that takes no placeholder for the text: the box must show exactly `text` (ADR-0153's reviewed input, whose
    /// echo check never accepted a folded text; whether it should is open, t-3219).
    pub(crate) fn screen_check_exact(&self, id: &AgentId, text: &str) -> Option<ScreenCheck> {
        self.look(id, text, false).map(|(check, _)| check)
    }

    /// [`Self::screen_check`], and what the box held at that same read, where it was read.
    pub(super) fn look(
        &self,
        id: &AgentId,
        text: &str,
        folded: bool,
    ) -> Option<(ScreenCheck, Option<String>)> {
        let e = self.agents.get(id)?;
        let term = e.terminal.as_ref()?;
        let kind = self.kinds.get(&e.agent.kind)?;
        let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let needle = squash(text);
        let pattern = kind.manifest.input_box.as_deref();
        let framed = pattern.is_some_and(Detector::input_box_is_framed);
        // ADR-0117 step 4: the screen is read under the terminal's lock, the rules matched after it is let go.
        // A bordered composer also needs its entire interior checked before typing.
        let (state, ready, typed, input, deep) = term.inspect(|t| {
            (
                kind.detector.read(t),
                kind.ready.read(t),
                (!needle.is_empty()).then(|| kind.typed.read(t)),
                (framed || !needle.is_empty()).then(|| Detector::input_box_text(t)),
                // t-3275: the screen check (never the exact one) also reads the whole height of the live bottom, for a box taller
                // than the twelve rows read above.
                (folded && !needle.is_empty())
                    .then(|| (Detector::input_box_text_deep(t), t.size().cols)),
            )
        });
        let captured = input
            .as_deref()
            .and_then(|input| Detector::input_box_in(pattern?, input));
        let holds = typed
            .as_ref()
            .is_some_and(|typed| kind.typed.decide(typed).is_some());
        let shows = typed.is_some_and(|typed| {
            kind.typed.decide(&typed).is_some()
                && captured.as_deref().is_some_and(|got| {
                    if folded {
                        kind.manifest.box_holds(got, text)
                    } else {
                        squash(got) == needle
                    }
                })
        });
        let (deep_shows, scrolled, deep_state) = match (&deep, shows) {
            (Some((screen, cols)), false) => Self::deep_box(kind, pattern, screen, *cols, text),
            _ => (false, false, None),
        };
        let decided = kind.detector.decide(&state);
        let check = ScreenCheck {
            // t-3275: when the box was read whole from the deep read, so was its prompt row, which the state rules read there.
            state: decided
                .as_ref()
                .map(|d| d.state)
                .or(deep_state.filter(|_| deep_shows)),
            waits: decided
                .as_ref()
                .and_then(|d| kind.manifest.waits_for(&d.rule_id)),
            ready_after: Duration::from_millis(
                kind.manifest
                    .waits
                    .as_ref()
                    .map_or(0, |w| u64::from(w.ready_after_ms)),
            ),
            ready: kind.ready.decide(&ready).is_some()
                && (!framed
                    || captured
                        .as_deref()
                        .is_some_and(|text| text.trim().is_empty())),
            shows: shows || deep_shows,
            scrolled,
            holds,
            shown: captured
                .as_deref()
                .map_or(0, |got| squash(got).chars().count()),
        };
        Some((check, captured))
    }

    /// t-3275: whether the bottom-most box in the deep read of the live bottom holds `text`: `(shows, scrolled, state)`. A `[[typed]]`
    /// rule must match from that box's top rule down (its `not` conditions over the whole read), and the box must hold the text: an
    /// ordinary box as [`agora_adapters::Manifest::box_holds`] says, a scrolled one (`[box_scroll]`) as
    /// [`agora_adapters::Manifest::scrolled_box_holds`] says. `scrolled` is true only for the latter. `state` is what the kind's state
    /// rules read on an ordinary box from its top rule down (its prompt row is there); a scrolled box has none to read.
    fn deep_box(
        kind: &KindEntry,
        pattern: Option<&str>,
        screen: &str,
        cols: u16,
        text: &str,
    ) -> (bool, bool, Option<AgentState>) {
        let typed = |from: usize| kind.typed.decide_box(&screen[from..], screen).is_some();
        let ordinary = pattern.and_then(|p| Detector::input_box_span(p, screen));
        match (ordinary, kind.manifest.scrolled_box(screen)) {
            // The lower box is the one read: an ordinary box under an old scrolled one, or a scrolled box under an old ordinary one.
            (Some((at, got)), scrolled)
                if scrolled.as_ref().is_none_or(|(top, _, _)| *top < at) =>
            {
                (
                    typed(at) && kind.manifest.box_holds(&got, text),
                    false,
                    kind.detector
                        .decide_box(&screen[at..], screen)
                        .map(|d| d.state),
                )
            }
            (_, Some((top, above, shown))) => {
                let held =
                    typed(top) && kind.manifest.scrolled_box_holds(above, &shown, text, cols);
                (held, held, None)
            }
            // No box at all (an ordinary box always takes the first arm when no scrolled one is there).
            _ => (false, false, None),
        }
    }

    /// ADR-0145: how an `AgentPrompt` for `id` is delivered now. `Gated` only for a terminal agent of a kind with `[[ready]]`,
    /// `[[typed]]` and `input_box` rules, in its startup window (since its process started, until a prompt was entered by the rule or
    /// [`crate::spawn::PROMPT_WAIT`] passed); the caller then delivers it with the rule and calls [`Self::startup_done`]. A kind
    /// without those rules, or an agent past its window, is `Open`, as before.
    pub fn startup_gate(&mut self, id: &AgentId) -> StartupGate {
        let Some(e) = self.agents.get_mut(id) else {
            return StartupGate::Open;
        };
        let Some(since) = e.startup else {
            return StartupGate::Open;
        };
        let ruled = self.kinds.get(&e.agent.kind).is_some_and(|k| {
            !k.manifest.ready.is_empty()
                && !k.manifest.typed.is_empty()
                && k.manifest.input_box.is_some()
        });
        if e.terminal.is_none() || !ruled || since.elapsed() >= crate::spawn::PROMPT_WAIT {
            e.startup = None;
            return StartupGate::Open;
        }
        if e.startup_prompt {
            return StartupGate::Busy;
        }
        e.startup_prompt = true;
        StartupGate::Gated
    }

    /// Whether `e`'s run is a `[host]` kind's, taken up from the holder after a node restart without its mode and token (ADR-0190
    /// Amendment D decision 6: an older node or holder started it): no notice and no wake reaches it until its next launch. Senders and
    /// `agora doctor` are told so (t-12464).
    pub(super) fn host_restarted(&self, e: &Entry) -> bool {
        e.terminal
            .as_ref()
            .is_some_and(|t| t.taken_up() && t.host_protocol().is_none())
            && self
                .kinds
                .get(&e.agent.kind)
                .is_some_and(|k| k.manifest.host.is_some())
    }

    /// ADR-0147: how a notice of waiting mesh messages reaches `id`, and whether it is in its startup window now (ADR-0145: no notice
    /// then). A terminal agent takes it only through the startup rule, so only one of a kind with `[mcp]`, `[[ready]]`, `[[typed]]`
    /// and `input_box` rules; a structured agent as a prompt between turns. `None` for any other agent, or one not running.
    pub fn notice_route(&self, id: &AgentId) -> Option<(crate::mesh_notice::Route, bool)> {
        if let Some(e) = self.agents.get(id).filter(|e| e.terminal.is_some()) {
            let starting = e.startup_prompt
                || e.startup
                    .is_some_and(|since| since.elapsed() < crate::spawn::PROMPT_WAIT);
            let mcp = self
                .kinds
                .get(&e.agent.kind)
                .is_some_and(|k| k.manifest.mcp.is_some());
            // ADR-0190 decision 3 (slice 4): a run started in host mode is told through its host (a notification it acknowledges),
            // never typed into.
            if self.host_protocol(id).is_some() {
                return mcp.then_some((crate::mesh_notice::Route::Host, starting));
            }
            // A `[host]` kind's run taken up from the holder after a node restart without its mode (Amendment D decision 3): whether it
            // was started in host mode is not known (the probe's answer now says nothing of how it was launched), so it is never typed
            // into and its host is unreachable until its next launch. A run this node launched keeps the mode of its launch: one
            // started as the screen kinds are (before the probe answered, or from an older program) is still typed into.
            if self.host_restarted(e) {
                return None;
            }
            // Only a kind that is given the mesh tools (`[mcp]`) can read what the notice is about; another would be told every 5
            // minutes forever. An adapter agent always gets them, in `session/start`.
            let ruled = self.kinds.get(&e.agent.kind).is_some_and(|k| {
                k.manifest.mcp.is_some()
                    && !k.manifest.ready.is_empty()
                    && !k.manifest.typed.is_empty()
                    && k.manifest.input_box.is_some()
            });
            return ruled.then_some((crate::mesh_notice::Route::Terminal, starting));
        }
        self.adapters
            .get(id)
            .filter(|e| e.running)
            .map(|_| (crate::mesh_notice::Route::Structured, false))
    }

    /// ADR-0147 Amendment C point 3: the current run of `id` has begun a turn: a terminal agent's first prompt was entered by the
    /// startup rule (or it was taken up from the holder), a structured agent's first turn was sent.
    pub fn first_prompt_entered(&self, id: &AgentId) -> bool {
        self.agents.get(id).is_some_and(|e| e.entered)
            || self.adapters.get(id).is_some_and(|e| e.rich.turned)
    }

    /// ADR-0145: a prompt [`Self::startup_gate`] let through is over; `entered` closes the agent's startup window. `refused`: nothing of
    /// it was left in the box, why, and what the last look saw ([`Self::startup_unsent`]).
    pub fn startup_done(
        &mut self,
        id: &AgentId,
        entered: bool,
        refused: Option<(&'static str, Option<ScreenCheck>)>,
    ) {
        let Some(e) = self.agents.get_mut(id) else {
            return;
        };
        e.startup_prompt = false;
        if entered {
            e.startup = None;
            e.entered = true;
            e.refused = None;
        } else if let (Some((reason, last)), Some(since)) = (refused, e.startup) {
            let before = e.refused.as_ref().filter(|r| r.since == since);
            e.refused = Some(super::StartupRefused {
                since,
                times: before.map_or(0, |r| r.times).saturating_add(1),
                after: since.elapsed(),
                reason,
                last,
            });
        }
    }

    /// t-15390: one log line for each agent whose startup window is over (its time passed, or its process ended or was replaced) with a
    /// prompt refused in it and none entered, so a report of a first message that never arrived brings its own evidence. Each window is
    /// told of once. Counts and rule names only, never the text or the screen.
    pub(super) fn startup_unsent(&mut self, now: Instant) -> Vec<String> {
        let mut lines = Vec::new();
        for (id, e) in &mut self.agents {
            let Some(since) = e.refused.as_ref().map(|r| r.since) else {
                continue;
            };
            let ended = e.terminal.is_none() || e.startup.is_some_and(|s| s != since);
            if !ended && now.saturating_duration_since(since) < crate::spawn::PROMPT_WAIT {
                continue;
            }
            let Some(r) = e.refused.take() else {
                continue;
            };
            lines.push(format!(
                "agent first prompt never entered: agent={} window={} refused={} reason={} after_ms={} state={:?} ready={} holds={}",
                id.as_str(),
                if ended { "ended" } else { "passed" },
                r.times,
                r.reason,
                r.after.as_millis(),
                r.last.and_then(|c| c.state),
                r.last.is_some_and(|c| c.ready),
                r.last.is_some_and(|c| c.holds),
            ));
        }
        lines
    }

    /// As if the startup window of `id` had passed, for a test that cannot wait [`crate::spawn::PROMPT_WAIT`].
    #[cfg(test)]
    pub(crate) fn startup_passed(&mut self, id: &AgentId) {
        if let Some(e) = self.agents.get_mut(id) {
            e.startup = None;
        }
    }

    /// ADR-0147 (review F3): the node begins typing a notice into terminal agent `id`. `false` (nothing begins) when it has no terminal,
    /// a prompt is being delivered by the startup rule, another notice is being typed, or a person's prompt is queued on its input line
    /// and not entered yet (verification 3).
    pub fn notice_begin(&mut self, id: &AgentId) -> bool {
        match self.agents.get_mut(id) {
            Some(e)
                if e.terminal.is_some()
                    && !e.startup_prompt
                    && !e.notice_typing
                    && e.prompts_typing == 0 =>
            {
                e.notice_typing = true;
                true
            }
            _ => false,
        }
    }

    /// ADR-0147 (review F3): the notice [`Self::notice_begin`] began is over, entered or not.
    pub fn notice_end(&mut self, id: &AgentId) {
        if let Some(e) = self.agents.get_mut(id) {
            e.notice_typing = false;
        }
    }

    /// ADR-0190 Amendment E: the Enter of the notice being typed into `id` is about to be written; `before` is the terminal's count of
    /// writes when its box was last looked at. Any other text's Enter (no notice is being typed) says nothing.
    pub(crate) fn notice_entering(&mut self, id: &AgentId, before: Option<u64>) {
        if let Some(e) = self.agents.get_mut(id).filter(|e| e.notice_typing) {
            e.wake_turn = e
                .terminal
                .as_ref()
                .zip(before)
                .map_or_else(Default::default, |(t, before)| {
                    crate::wake_turn::WakeTurn::entered(t.launch(), before)
                });
        }
    }

    /// The Enter [`Self::notice_entering`] was said for could not be sent.
    pub(crate) fn notice_not_entered(&mut self, id: &AgentId) {
        if let Some(e) = self.agents.get_mut(id).filter(|e| e.notice_typing) {
            e.wake_turn = Default::default();
        }
    }

    /// The terminal's count of writes ([`crate::terminal::TerminalHandle::inputs`]).
    pub(crate) fn terminal_writes(&self, id: &AgentId) -> Option<u64> {
        self.terminal(id).map(|t| t.inputs())
    }

    /// ADR-0147 (verification 3): a person's prompt for terminal agent `id` is queued on its input line; [`Self::prompt_typing_end`]
    /// once its Enter was written (or it was not queued). No notice begins meanwhile, so none lands after the person's Enter.
    pub fn prompt_typing_begin(&mut self, id: &AgentId) {
        if let Some(e) = self.agents.get_mut(id) {
            e.prompts_typing = e.prompts_typing.saturating_add(1);
        }
    }

    pub fn prompt_typing_end(&mut self, id: &AgentId) {
        if let Some(e) = self.agents.get_mut(id) {
            e.prompts_typing = e.prompts_typing.saturating_sub(1);
        }
    }

    /// ADR-0147 (review F3): a notice is being typed into `id` now.
    pub fn notice_typing(&self, id: &AgentId) -> bool {
        self.agents.get(id).is_some_and(|e| e.notice_typing)
    }

    /// ADR-0057: whether a scoped grant ("up to N more without asking") may cover `kind`: only a kind with an agent integration (a
    /// mesh section, an adapter or a structured mode) whose program (`process.launch`, else `structured.acp.argv`, else
    /// `adapter.command`) is not a shell, a wrapper or an interpreter, however many screen rules it has: a grant there would mean "run
    /// any N programs without asking". Unknown kinds are not grantable.
    pub fn grantable(&self, kind: &str) -> bool {
        let Some(k) = self.kinds.get(kind) else {
            return false;
        };
        let m = &k.manifest;
        let integrated = m.mcp.is_some() || m.adapter.is_some() || m.structured.is_some();
        let program = m
            .process
            .launch
            .first()
            .or_else(|| {
                m.structured
                    .as_ref()
                    .and_then(|s| s.acp.as_ref())
                    .and_then(|a| a.argv.first())
            })
            .or_else(|| m.adapter.as_ref().and_then(|a| a.command.first()));
        kind != "shell" && integrated && program.is_some_and(|p| !runs_anything(p))
    }

    /// ADR-0057: the footer and marker texts the kind's `[[typed]]` rules require on screen. A prompt that contains one could stand in
    /// for the real footer, so such a prompt is never typed.
    pub fn typed_markers(&self, kind: &str) -> Vec<String> {
        let Some(k) = self.kinds.get(kind) else {
            return Vec::new();
        };
        k.manifest
            .typed
            .iter()
            .flat_map(|r| {
                r.contains.iter().cloned().chain(
                    r.all
                        .iter()
                        .chain(&r.any)
                        .filter_map(|c| c.contains.clone()),
                )
            })
            .collect()
    }

    /// The node's confinement (ADR-0047), for checks made before a start: each agent's by its project and kind (decision 1).
    pub fn sandboxes(&self) -> &crate::sandbox::Sandboxes {
        &self.sandbox
    }

    /// ADR-0084: sets the secrets this node holds and the policy's `credentials.<kind>` lines.
    pub fn set_credentials(&mut self, credentials: crate::credentials::Credentials) {
        self.credentials = credentials;
    }

    /// ADR-0134: where the owner's accounts are kept (read again at each launch: `agora node account use` changes it while the node
    /// runs).
    pub fn set_accounts(&mut self, accounts: crate::accounts::AccountStore) {
        self.accounts = Some(accounts);
    }

    /// ADR-0134 Amendment A: the data folder of the session ledger an account's move consults ([`Self::account_in_use`]).
    pub fn set_account_ledger(&mut self, data: std::path::PathBuf) {
        self.account_ledger = Some(data);
    }

    /// ADR-0134: the configuration variable and folder an agent of `kind` in `project` launches with, when the owner chose an account
    /// for the kind; `None` when none was chosen (its ordinary configuration, as before). A chosen account is used or the launch is
    /// refused, never replaced. Also the check every start path makes first ([`Self::refuse_unconfinable`]); only
    /// [`Self::launch_account`] records anything.
    ///
    /// Amendment A: a confined launch gets the account's folder beside the node's data (the caller adds it to the profile with
    /// [`grant_account`]); one still at the old place is moved first when no run uses it, else refused (`confined`). An account a
    /// confined run wrote is held to that confinement: a launch confined less strictly is refused (`confinement`) until the owner
    /// runs `agora node account trust`.
    ///
    /// ADR-0134 decision 4 (M3.10): `choice` says which account: the kind's (as before), none, the one a window asked for, or the one
    /// an earlier run of the agent used ([`Self::account_choice`]).
    pub(super) fn account_launch(
        &self,
        project: &str,
        kind: &str,
        choice: &crate::accounts::AccountChoice,
    ) -> Result<Option<AccountLaunch>, SupervisorError> {
        use crate::accounts::AccountChoice;
        let refused = |reason| SupervisorError::AccountUnavailable(kind.to_string(), reason);
        let gone = |c: &AccountChoice| match c {
            AccountChoice::Recorded(_) => "removed",
            _ => "missing",
        };
        let Some(store) = &self.accounts else {
            return match choice {
                AccountChoice::Kind | AccountChoice::Ordinary => Ok(None),
                c => Err(refused(gone(c))),
            };
        };
        let account = match choice {
            AccountChoice::Ordinary => return Ok(None),
            AccountChoice::Kind => {
                let Some(account) = store.chosen(kind).map_err(|_| refused("unreadable"))? else {
                    return Ok(None);
                };
                account
            }
            AccountChoice::Requested(id) | AccountChoice::Recorded(id) => {
                let found = store
                    .list()
                    .map_err(|_| refused("unreadable"))?
                    .into_iter()
                    .find(|a| a.id == *id && a.kind == kind);
                match found {
                    Some(a) => a,
                    None => {
                        // Decision 5: the node's record says a launch named an account it could not use.
                        store.audit("launch", id, kind, gone(choice));
                        return Err(refused(gone(choice)));
                    }
                }
            }
        };
        let Some(env) = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.accounts.as_ref())
            .and_then(|a| a.config_dir_env.clone())
        else {
            return Err(refused("no_isolation"));
        };
        let level = self.sandbox.for_agent(project, kind).level;
        if let Some(held) = store
            .strictest(&account.id)
            .map_err(|_| refused("unreadable"))?
        {
            if level.strictest(held) != level {
                store.audit("account_grant", &account.id, kind, "refused");
                return Err(refused("confinement"));
            }
        }
        if level == crate::sandbox::Level::Off {
            let root = store
                .ready_root(&account.id)
                .ok_or_else(|| refused("missing"))?;
            return Ok(Some((env, root, account.id)));
        }
        // Where the platform cannot grant the folder, or the node has no home of its own, a confined launch with an account stays
        // refused.
        if !agora_platform::ACCOUNT_FOLDER_GRANT {
            return Err(refused("confined"));
        }
        if store.grantable_root(&account.id).is_none() {
            let in_use = |a: &crate::accounts::Account| self.account_in_use(a);
            store.migrate_only(&account.id, &in_use);
        }
        let root = store.grantable_root(&account.id).ok_or_else(|| {
            refused(if store.ready_root(&account.id).is_some() {
                "confined"
            } else {
                "missing"
            })
        })?;
        Ok(Some((env, root, account.id)))
    }

    /// Amendment A, point 4: whether a running agent of this node or a run the session ledger keeps (held or interrupted) may use
    /// `account`: one that started with it, or one whose account the ledger does not know (an older node's), of the same kind.
    pub(crate) fn account_in_use(&self, account: &crate::accounts::Account) -> bool {
        let live = self
            .launched_accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .any(|a| a == &account.id);
        live || self
            .account_ledger
            .as_deref()
            .is_some_and(|data| crate::accounts::kept_run_uses(data, account))
    }

    /// ADR-0134: the account decision of one launch, made once, noted for the session ledger with the launch's confinement level.
    pub(super) fn launch_account(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
    ) -> Result<Option<AccountLaunch>, SupervisorError> {
        let choice = self.account_choice(Some(id));
        let account = self.account_launch(project, kind, &choice)?;
        // ADR-0134 decisions 4 and 5 (M3.10): a launch that named its account, or resumed with the recorded one, is recorded.
        if let (
            crate::accounts::AccountChoice::Requested(a)
            | crate::accounts::AccountChoice::Recorded(a),
            Some(store),
        ) = (&choice, &self.accounts)
        {
            store.audit("launch", a, kind, "done");
        }
        let level = self.sandbox.level_for(project, kind);
        // Amendment A, point 3: the hold is recorded before the agent runs, so a crash right after cannot leave the folder written by a
        // confined run and not held to it.
        if let (Some((_, _, account_id)), Some(store)) = (&account, &self.accounts) {
            if level != crate::sandbox::Level::Off {
                if store.hold_to(account_id, level).is_err() {
                    return Err(SupervisorError::AccountUnavailable(
                        kind.to_string(),
                        "unreadable",
                    ));
                }
                store.audit("account_grant", account_id, kind, "done");
            }
        }
        self.note_account(id, account.as_ref().map(|a| a.2.as_str()));
        self.note_level(id, level);
        Ok(account)
    }

    /// t-574 (ADR-0134 decision 5): the account the agent's current launch uses (`None`: its ordinary configuration), kept for the
    /// node's session ledger, so removing an account is refused only while a run that started with it runs or waits to be resumed.
    /// t-577 (ADR-0047): the confinement level the agent's current launch gets, kept for the node's session ledger, so a run the holder
    /// keeps through a node restart can say that a restart would confine it more.
    pub(super) fn note_level(&self, id: &AgentId, level: crate::sandbox::Level) {
        self.launched_levels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.clone(), level.name());
    }

    /// ADR-0197 (t-11275): how a job of `id`'s coming launch gets its environment, as that launch is made; its run takes it when it is
    /// told ([`JobEnvs`]).
    pub(super) fn note_job_env(&self, id: &AgentId, recipe: crate::jobs::env::Recipe) {
        self.job_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .note(id, recipe);
    }

    /// ADR-0197 (t-11275): the recipe of `id`'s current run; `None` for a run this node did not launch (one taken up after a restart)
    /// or one that ended.
    pub(crate) fn job_env(&self, id: &AgentId) -> Option<crate::jobs::env::Recipe> {
        self.job_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .of(id)
            .cloned()
    }

    /// ADR-0197: the login names of `kind` as this node knows them now: its declared credential variables and the names it scrubs for it.
    pub(super) fn kind_logins(&self, kind: &str) -> Vec<String> {
        let mut logins = self.declared_credentials().remove(kind).unwrap_or_default();
        logins.extend(self.credential_plan(kind).scrub);
        logins
    }

    /// [`Self::kind_logins`] of `id`'s kind (none for an agent this node does not hold).
    pub(super) fn job_logins(&self, id: &AgentId) -> Vec<String> {
        let kind = self
            .agents
            .get(id)
            .map(|e| e.agent.kind.clone())
            .or_else(|| self.adapters.get(id).map(|e| e.agent.kind.clone()));
        kind.map(|k| self.kind_logins(&k)).unwrap_or_default()
    }

    /// t-18809: the agents this node's start left running in a keeper that did not answer: what their runs keep on disk is not swept.
    /// t-19518: nor is what an agent keeps that the node's ledger may have `forgotten`.
    pub(crate) fn spare_left(
        &mut self,
        agents: std::collections::BTreeSet<String>,
        forgotten: super::Forgotten,
    ) {
        self.left_running = agents;
        self.forgotten = forgotten;
    }

    /// t-18809: an agent of [`Self::spare_left`] was stopped or forgotten before any start took it up: no event of this supervisor says
    /// its end, so the caller takes its files away. `None` when it is not one of them, or runs here again by now. Else what is left to
    /// do once the lock is let go (it deletes files).
    pub(crate) fn left_is_over(&mut self, id: &AgentId) -> Option<impl FnOnce()> {
        if !self.left_running.remove(id.as_str())
            || self.agents.contains_key(id)
            || self.adapters.contains_key(id)
        {
            return None;
        }
        let (jobs, data) = (self.jobs_data.clone(), self.account_ledger.clone());
        let agent = id.as_str().to_string();
        Some(move || {
            if let Some(jobs) = jobs {
                crate::jobs::env::forget_kept(&jobs, &agent);
            }
            if let Some(data) = data {
                let _ = crate::terminal_modes::forget(&data, &agent);
            }
        })
    }

    /// ADR-0197: at a node's start, once the runs the holder kept are taken up: the kept recipes of every other agent go, but those of
    /// [`Self::spare_left`].
    pub fn sweep_job_envs(&self) {
        let Some(data) = self.jobs_data.as_deref() else {
            return;
        };
        let keep = self
            .job_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .bound_agents();
        crate::jobs::env::sweep_kept(data, |id| {
            keep.iter().any(|k| k == id) || self.left_running.contains(id) || (self.forgotten)(id)
        });
    }

    /// ADR-0197: an adapter's plan, its jobs' recipe noted first (every adapter launch is planned here: a start, a restart, a resume).
    pub(super) fn adapter_plan(
        &self,
        planned: super::AdapterPlanned,
        temp: crate::sandbox::TempBefore,
    ) -> super::AdapterPlan {
        self.note_job_env(&planned.id, self.adapter_job_recipe(&planned));
        super::AdapterPlan::new(planned, temp)
    }

    /// ADR-0197: how an adapter's jobs get their environment: from a clean base as the adapter itself, with the kind's `[adapter] env`
    /// and a confined run's temp, never a login: the launch's credential variables, the kind's declared ones, the names the node scrubs
    /// for the kind.
    pub(super) fn adapter_job_recipe(
        &self,
        planned: &super::AdapterPlanned,
    ) -> crate::jobs::env::Recipe {
        let mut logins: Vec<String> = planned.credentials.iter().map(|(n, _)| n.clone()).collect();
        logins.extend(self.kind_logins(&planned.kind));
        let confined = planned.sandbox.is_some();
        let kind_env: Vec<(String, String)> = planned
            .spec
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        crate::jobs::env::Recipe::of_adapter(
            &kind_env,
            &logins,
            confined,
            super::launch_temp(planned.sandbox.as_ref(), &planned.worktree).as_deref(),
        )
    }

    /// ADR-0134 decisions 4 and 5 (M3.10): which account a launch of `id` uses (`None`: an agent that has no id yet, the checks
    /// before a start). An agent that ran before keeps the account its run used (also an empty one: its ordinary configuration), so a
    /// restart after a crash or a resume never switches identity; a new start takes the one its request named
    /// ([`Self::account_for_next_start`]), else the kind's.
    pub(super) fn account_choice(&self, id: Option<&AgentId>) -> crate::accounts::AccountChoice {
        let recorded = id.and_then(|id| {
            self.launched_accounts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(id)
                .cloned()
        });
        match recorded {
            Some(a) => crate::accounts::AccountChoice::recorded(&a),
            None => self
                .next_account
                .clone()
                .unwrap_or(crate::accounts::AccountChoice::Kind),
        }
    }

    /// ADR-0134 decision 4 (M3.10): the account the next start uses (a window's choice); [`Self::forget_next_account`] after the
    /// start, whatever happened.
    pub fn account_for_next_start(&mut self, choice: crate::accounts::AccountChoice) {
        self.next_account = Some(choice);
    }

    pub fn forget_next_account(&mut self) {
        self.next_account = None;
    }

    /// ADR-0154: the earlier conversation the next start continues (the tool's own id, which the caller checked against the kind's list
    /// for the folder and against the node's agents); [`Self::forget_next_session`] after the start, whatever happened.
    pub fn session_for_next_start(&mut self, session: String) {
        self.next_session = Some(session);
    }

    pub fn forget_next_session(&mut self) {
        self.next_session = None;
    }

    /// ADR-0154: whether `kind` can list its earlier conversations and continue one: its manifest has `[sessions]` and a `[resume]
    /// argv`, and it runs in a terminal (a structured agent's sessions are its bridge's). Amendment A: or its `[sessions]` are JSON
    /// documents and it is a chat kind the node's own ACP bridge runs (no adapter of its own), which loads a picked one or none.
    pub fn keeps_sessions(&self, kind: &str) -> bool {
        self.kinds.get(kind).is_some_and(|k| {
            let m = &k.manifest;
            match &m.sessions {
                Some(sp) if sp.document() => {
                    m.adapter.is_none() && m.driver(&bridge_program()).is_some()
                }
                Some(_) => {
                    m.resume.as_ref().is_some_and(|r| !r.argv.is_empty())
                        && m.driver(&bridge_program()).is_none()
                }
                None => false,
            }
        })
    }

    /// ADR-0154: where `kind`'s earlier conversations are for a start with the account `choice`: its `[sessions]` and `[reply]`, with
    /// the glob expanded in the account's folder when the start would use one (no conversation crosses accounts), else in the kind's
    /// own. `None`: the kind keeps none ([`Self::keeps_sessions`]), or this node has no home folder. Read-only: unlike a start, it
    /// writes no account audit row and moves no account folder (the start that picks one still checks the account in full).
    pub fn sessions_source(
        &self,
        kind: &str,
        choice: &crate::accounts::AccountChoice,
    ) -> Result<Option<crate::session_list::Owned>, SupervisorError> {
        if !self.keeps_sessions(kind) {
            return Ok(None);
        }
        let Some(m) = self.kinds.get(kind).map(|k| &k.manifest) else {
            return Ok(None);
        };
        let Some(spec) = m.sessions.clone() else {
            return Ok(None);
        };
        let account = self.sessions_account_root(kind, choice)?;
        let Some(home) = crate::usage_files::home_dir() else {
            return Ok(None);
        };
        let dir = account
            .as_ref()
            .map(|(_, root)| root.to_string_lossy().into_owned());
        let Some(glob) = spec.expanded_glob(&home.to_string_lossy(), dir.as_deref()) else {
            return Ok(None);
        };
        Ok(Some(crate::session_list::Owned {
            spec,
            reply: m.reply.clone(),
            glob,
            account: account.map(|(id, _)| id),
        }))
    }

    /// ADR-0154: the account `choice` names for `kind` and its folder, as [`Self::account_launch`] resolves them but without its side
    /// effects or its confinement check: `None` for the kind's own login, the same refusals for an account that is gone or a kind with
    /// no account isolation.
    fn sessions_account_root(
        &self,
        kind: &str,
        choice: &crate::accounts::AccountChoice,
    ) -> Result<Option<(String, PathBuf)>, SupervisorError> {
        use crate::accounts::AccountChoice;
        let refused = |reason| SupervisorError::AccountUnavailable(kind.to_string(), reason);
        let gone = |c: &AccountChoice| match c {
            AccountChoice::Recorded(_) => "removed",
            _ => "missing",
        };
        let Some(store) = &self.accounts else {
            return match choice {
                AccountChoice::Kind | AccountChoice::Ordinary => Ok(None),
                c => Err(refused(gone(c))),
            };
        };
        let id = match choice {
            AccountChoice::Ordinary => return Ok(None),
            AccountChoice::Kind => match store.chosen(kind).map_err(|_| refused("unreadable"))? {
                Some(a) => a.id,
                None => return Ok(None),
            },
            AccountChoice::Requested(id) | AccountChoice::Recorded(id) => {
                store
                    .list()
                    .map_err(|_| refused("unreadable"))?
                    .into_iter()
                    .find(|a| a.id == *id && a.kind == kind)
                    .ok_or_else(|| refused(gone(choice)))?
                    .id
            }
        };
        let isolated = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.accounts.as_ref())
            .is_some_and(|a| a.config_dir_env.is_some());
        if !isolated {
            return Err(refused("no_isolation"));
        }
        let root = store.ready_root(&id).ok_or_else(|| refused("missing"))?;
        Ok(Some((id, root)))
    }

    /// ADR-0154: the conversations the node's terminal agents have now, `(agent, session)`: those of agents that are live (running,
    /// waiting to restart, between the steps of a start or a stop). An agent that has ended keeps its entry but no longer holds its
    /// conversation: it can be continued (#1289). Amendment A: and those of the live chat agents of a kind whose conversations a
    /// person may pick ([`Self::keeps_sessions`]): the conversation their bridge loaded or opened.
    pub fn running_sessions(&self) -> Vec<(String, String)> {
        let terminal = self
            .agents
            .iter()
            .filter(|(id, _)| self.live(id))
            .filter_map(|(id, e)| Some((id.as_str().to_string(), e.agent.session.clone()?)));
        let chat = self
            .adapters
            .iter()
            .filter(|(id, e)| self.live(id) && self.keeps_sessions(&e.agent.kind))
            .filter_map(|(id, e)| Some((id.as_str().to_string(), e.agent.session.clone()?)));
        // A picked conversation a start is loading without the lock (its agent not put back yet).
        let loading: Vec<(String, String)> = self
            .picks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(session, id)| (id.as_str().to_string(), session.clone()))
            .collect();
        terminal.chain(chat).chain(loading).collect()
    }

    /// ADR-0154: the command that continues `session` for `kind`: its `[resume] argv` with the id, only for an id that may go on a
    /// command line.
    /// ADR-0154: the command that continues the earlier conversation `session` a start picked, and what the run's session is then:
    /// with `[resume] fork_args` a new id the node chooses, forked from it (ADR-0118 Amendment D), as any resume of the kind.
    pub(super) fn picked_session_argv(
        &self,
        kind: &str,
        session: &str,
    ) -> Option<(Vec<String>, NextSession)> {
        if !self.keeps_sessions(kind) || !crate::session_files::argv_safe(session) {
            return None;
        }
        self.kinds.get(kind)?.manifest.resume.as_ref()?;
        let (argv, native, next, _) = self.argv_for_resume(kind, Some(session), false, false);
        native.then_some((argv, next))
    }

    pub(crate) fn accepts_prompt(&self, kind: &str) -> bool {
        self.keeps_sessions(kind)
            && self
                .kinds
                .get(kind)
                .and_then(|k| k.manifest.sessions.as_ref())
                .is_some_and(|s| s.launch_args && s.append_system_prompt)
    }

    pub(crate) fn prompt_for_next_start(&mut self, text: Option<String>) {
        self.next_prompt = text;
    }

    pub(crate) fn restore_prompt(&mut self, id: &AgentId, text: String) {
        if let Some(entry) = self.agents.get_mut(id) {
            entry.extras.prompt = Some(text);
        }
    }

    /// ADR-0154 (`[sessions] launch_args`): whether a continued conversation keeps the start's launch options and settings.
    pub(crate) fn picked_session_keeps_options(&self, kind: &str) -> bool {
        self.kinds
            .get(kind)
            .and_then(|k| k.manifest.sessions.as_ref())
            .is_some_and(|s| s.launch_args)
    }

    /// A node-chosen id alone does not prove a conversation was saved (ADR-0179).
    pub(crate) fn check_before_resume(&self, kind: &str) -> bool {
        self.keeps_sessions(kind)
            && self
                .kinds
                .get(kind)
                .and_then(|k| k.manifest.sessions.as_ref())
                .is_some_and(|s| s.id_filename)
    }

    /// ADR-0060 Amendment B: revalidate recorded launch choices before a cold resume or an eligible manual Start again.
    pub(crate) fn restore_launch(
        &mut self,
        id: &AgentId,
        saved: &crate::ledger::Entry,
        policy: Option<&crate::daemon::Policy>,
        continuing_session: bool,
    ) {
        let Some(kind) = self.kinds.get(&saved.kind) else {
            return;
        };
        let mut choice = LaunchChoice::default();
        if let Some(policy) = policy {
            let owner_started = saved.parent_agent_id.is_empty()
                && saved.parent_node_id.is_empty()
                && saved.parent_run.is_none()
                && saved.start_grant_id.is_empty();
            let sandbox = policy.sandbox.for_agent(&saved.project_id, &saved.kind);
            let actual = self.sandbox.for_agent(&saved.project_id, &saved.kind);
            let confined = sandbox.level != crate::sandbox::Level::Off
                && sandbox.enforceable()
                && actual.level != crate::sandbox::Level::Off
                && actual.enforceable();
            let options = if owner_started {
                &saved.launch_options[..]
            } else {
                &[]
            };
            choice = crate::launch_options::resume_options(
                &kind.manifest,
                options,
                owner_started && saved.skips_permissions,
                policy.skip_permissions,
                confined,
                !policy.resume.no_restore_permissions,
            );
        }
        // ADR-0179: keep settings for terminal kinds that accept them on a saved session.
        if continuing_session
            && self.picked_session_keeps_options(&saved.kind)
            && self.agents.contains_key(id)
        {
            let settings =
                crate::launch_options::resume_settings(&kind.manifest, &saved.launch_settings);
            choice.args.extend(settings.args);
            choice.settings = settings.settings;
            // t-11427: what the person did not confirm again is off, even where the tool keeps it in its own session.
            let off = crate::launch_options::permissions_off_args(&kind.manifest, &choice);
            choice.args.extend(off);
        }
        if let Some(entry) = self.agents.get_mut(id) {
            entry.extras.options.clone_from(&choice.args);
            entry.launch = choice;
        } else if let Some(entry) = self.adapters.get_mut(id) {
            entry.spec.command.extend(choice.args.iter().cloned());
            entry.launch = choice;
        }
    }

    /// ADR-0134 decision 5 (M3.10): an agent brought back from the session ledger keeps the account its run started with.
    pub(super) fn recall_account(&self, id: &AgentId, account: &str) {
        self.note_account(id, Some(account));
    }

    /// ADR-0134 decision 4 (M3.10): the node's accounts and the cache of their statuses, for a window's list.
    pub fn account_store(&self) -> Option<crate::accounts::AccountStore> {
        self.accounts.clone()
    }

    pub fn account_statuses(&self) -> std::sync::Arc<crate::accounts::StatusCache> {
        self.account_status.clone()
    }

    /// ADR-0149: the ordinary configuration for a read-only login check. If node policy supplies a credential for this tool,
    /// its effective login cannot be verified without giving that credential to the probe.
    pub(crate) fn default_login_spec(
        &self,
        kind: &str,
    ) -> Option<crate::accounts::DefaultLoginSpec> {
        let manifest = &self.kinds.get(kind)?.manifest;
        let accounts = manifest.accounts.clone()?;
        accounts.default_login?;
        let config_env = manifest.default_login_config_env()?;
        if accounts.credential_env.iter().any(|name| {
            manifest.process.env.contains_key(name)
                || (self.credentials.listed(kind).contains(name)
                    && (std::env::var_os(name).is_some()
                        || self.credentials.store().is_some_and(|s| s.has(name))))
        }) {
            return None;
        }
        let config_dir = manifest
            .process
            .env
            .get(config_env)
            .map(std::ffi::OsString::from)
            .or_else(|| std::env::var_os(config_env));
        Some(crate::accounts::DefaultLoginSpec {
            accounts,
            config_env: config_env.into(),
            config_dir,
            scrub: self
                .declared_credentials()
                .into_values()
                .flatten()
                .collect(),
        })
    }

    /// ADR-0134 (t-6641): the account folder `id`'s current run was launched in (the folder its `[accounts] config_dir_env` names),
    /// which names where the run's session and usage files are ([`agora_adapters::manifest::Manifest::run_glob`]). `Ok(None)`: a run
    /// in its ordinary configuration, or one this node did not launch. `Err`: a run in an account whose folder is not a real folder now
    /// ([`crate::accounts::AccountStore::ready_root`]: gone, or a link put in its place): none of its files is read, never the
    /// ordinary folder's in its stead.
    pub(super) fn run_account_dir(&self, id: &AgentId) -> Result<Option<String>, ()> {
        let launched = self
            .launched_accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .filter(|a| !a.is_empty())
            .cloned();
        let Some(account) = launched else {
            return Ok(None);
        };
        let root = self
            .accounts
            .as_ref()
            .ok_or(())?
            .ready_root(&account)
            .ok_or(())?;
        Ok(Some(root.to_string_lossy().into_owned()))
    }

    pub(super) fn note_account(&self, id: &AgentId, account: Option<&str>) {
        self.launched_accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.clone(), account.unwrap_or_default().to_string());
    }

    /// The kind's own credential names (`[accounts] credential_env`): with an account chosen, none of them reaches the agent, from the
    /// node's store or from what it inherited, so a key cannot take the place of the account's own login.
    pub(super) fn own_credential_names(&self, kind: &str) -> Vec<String> {
        self.kinds
            .get(kind)
            .and_then(|k| k.manifest.accounts.as_ref())
            .map(|a| a.credential_env.clone())
            .unwrap_or_default()
    }

    /// ADR-0084: every kind's `credential_env`, from the manifests registered.
    pub fn declared_credentials(&self) -> BTreeMap<String, Vec<String>> {
        self.kinds
            .iter()
            .filter_map(|(k, e)| {
                let names = &e.manifest.accounts.as_ref()?.credential_env;
                (!names.is_empty()).then(|| (k.clone(), names.clone()))
            })
            .collect()
    }

    /// ADR-0162 (b): the kind's login names it reads from an inherited descriptor, each with the variable naming that descriptor
    /// (`[accounts] credential_fd_env`).
    pub(super) fn credential_fd_vars(&self, kind: &str) -> BTreeMap<String, String> {
        self.kinds
            .get(kind)
            .and_then(|k| k.manifest.accounts.as_ref())
            .map(|a| a.credential_fd_env.clone())
            .unwrap_or_default()
    }

    /// ADR-0084: what an agent of `kind` gets and loses in its environment.
    pub(super) fn credential_plan(&self, kind: &str) -> crate::credentials::Plan {
        self.credentials
            .plan(kind, &self.declared_credentials(), |n| {
                std::env::var(n).ok()
            })
    }

    /// ADR-0084: the variables an adapter of `kind` is given (an adapter starts from a clean environment, so nothing is scrubbed).
    /// ADR-0134: with the launch's account ([`Self::launch_account`]) that account's variable is all it gets (a decision that refused
    /// the start never reaches here: leaving the variable out would quietly give it its ordinary configuration).
    pub(super) fn credential_vars(
        &self,
        kind: &str,
        account: Option<&AccountLaunch>,
    ) -> Vec<(String, String)> {
        if let Some((env, root, _)) = account {
            return vec![(env.clone(), root.display().to_string())];
        }
        self.credential_plan(kind)
            .set
            .into_iter()
            .map(|(n, v)| (n, v.expose().to_string()))
            .collect()
    }

    /// Installs the hook that gives each launching agent a mesh endpoint.
    pub(crate) fn set_run_hook(&mut self, hook: RunHook) {
        self.run_hook = Some(hook);
    }

    pub(super) fn notify_run(&self, id: &AgentId, project: &str, run: Option<[u8; 16]>) {
        let logins = || self.job_logins(id);
        self.job_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .told(id, run, self.jobs_data.as_deref(), &logins);
        if let Some(hook) = &self.run_hook {
            hook(id, project, run);
        }
    }

    /// t-12146: `id`'s run really ended, by a stop or by its process's own end: its job recipe goes, the kept file included
    /// ([`JobEnvs::ended`]). Never called while a node lets its held agents go (their runs go on in the holder).
    /// The run that ends is the agent's current one, read here: the file is named by the agent, so only that run's goes.
    pub(super) fn end_job_env(&self, id: &AgentId) {
        let Some(run) = self.run_of(id) else {
            return;
        };
        self.job_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ended(id, &run, self.jobs_data.as_deref());
    }

    pub(super) fn publish_run(&self, id: &AgentId) {
        if let Some(e) = self.agents.get(id).filter(|e| e.terminal.is_some()) {
            self.notify_run(id, &e.agent.project.to_string(), e.run_id);
        } else if let Some(e) = self.adapters.get(id).filter(|e| e.running) {
            self.notify_run(id, &e.agent.project.to_string(), e.run_id);
        } else {
            self.notify_run(id, "", None);
        }
    }

    /// ADR-0122: where an agent's shared MCP servers come from (only a kind whose manifest says `[mcp] shared_flag` or `server_flag` gets them).
    pub fn set_shared_hook(&mut self, hook: SharedHook) {
        self.shared_hook = Some(hook);
    }

    /// ADR-0122 Amendment B decision 5: how a Codex version is probed before its agents get skills from its plugin cache.
    pub fn set_skills_probe(&mut self, probe: SkillsProbe) {
        self.skills_probe = Some(probe);
    }

    /// ADR-0122 step 5: what a fresh launch of `kind` asks for its skills: how its kind takes them, and whether its tool's version loads
    /// them so. Only Codex's plugin cache is probed (its version, once); every other layout was checked when its manifest was written.
    pub(super) fn skills_ask(&self, id: &AgentId, kind: &str) -> Option<SkillsAsk> {
        let manifest = &self.kinds.get(kind)?.manifest;
        let sk = manifest.skills.as_ref()?;
        let loads = match sk.layout {
            agora_adapters::manifest::SkillsLayout::CodexPluginCache => {
                let program = manifest.process.launch.first();
                let flag =
                    agora_adapters::inject::plugin_args(sk, &crate::codex_probe::plugin_id());
                match (program, flag, &self.skills_probe) {
                    (Some(program), Ok(flag), Some(probe)) => probe(program, &flag),
                    _ => false,
                }
            }
            _ => true,
        };
        // ADR-0134 (t-6641): the launch noted its account before it asks (`launch_account`); a folder not ready now was refused there.
        let home = (sk.layout == agora_adapters::manifest::SkillsLayout::CodexPluginCache)
            .then(|| self.run_account_dir(id).ok().flatten().map(PathBuf::from))
            .flatten();
        Some(SkillsAsk {
            layout: sk.layout,
            loads,
            home,
        })
    }

    /// ADR-0133 decision 2: where an agent's kept shared servers and skills are, for a restart after a take-up (`KeptSharedHook`).
    pub fn set_kept_shared_hook(&mut self, hook: KeptSharedHook) {
        self.kept_shared_hook = Some(hook);
    }

    /// ADR-0122: what is taken out of an agent's shared items before its process is started again (`RestartSharedHook`).
    pub fn set_restart_shared_hook(&mut self, hook: RestartSharedHook) {
        self.restart_shared_hook = Some(hook);
    }

    /// The arguments (and the files a confined process may read) that give a restarted agent taken up from the holder the shared
    /// servers' file and skills' folder kept for it, when its kind takes them and they are there; nothing is written or given anew.
    pub(super) fn kept_shared_extras(
        &self,
        id: &AgentId,
        kind: &str,
    ) -> (Vec<String>, Vec<PathBuf>) {
        let (Some(hook), Some(k)) = (&self.kept_shared_hook, self.kinds.get(kind)) else {
            return (Vec::new(), Vec::new());
        };
        let (servers_file, skills_dir) = hook(id, k.manifest.skills.as_ref().map(|s| s.layout));
        let (mut argv, mut read) = (Vec::new(), Vec::new());
        if let Some(spec) = k
            .manifest
            .mcp
            .as_ref()
            .filter(|m| !m.shared_flag.is_empty())
        {
            if servers_file.is_file() {
                if let Ok(args) = agora_adapters::inject::shared_args(spec, &servers_file) {
                    argv.extend(args);
                    read.push(servers_file);
                }
            }
        }
        if let Some(sk) = &k.manifest.skills {
            if crate::shared_items::skills_kept_on_disk(&skills_dir, sk.layout) {
                if let Ok(args) = crate::shared_items::skills_flag(sk, &skills_dir, id.as_str()) {
                    argv.extend(args);
                    read.push(skills_dir);
                }
            }
        }
        (argv, read)
    }

    /// ADR-0122 for adapter kinds (M8.4): the shared skills an adapter launch of a kind whose `[skills]` names a variable gets, as that
    /// variable set to the agent's skills folder and the folder a confined process may read; `None` for any other kind, or when it
    /// gets no skill. One path for every adapter launch. `Fresh` (a start, a resume) is given anew through the shared hook, which
    /// writes the folder (a start that then fails drops it through the abort hook). `Kept` (the same agent's process started again,
    /// after a crash or a take-up) is never given anew: the restart hook first takes out what was revoked since and writes the folder
    /// again with nothing but the skills still given, then the folder is used if any skill is left in it.
    pub(super) fn adapter_skills(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        launch: SharedLaunch,
    ) -> Option<AdapterSkills> {
        let Some(sk) = self.kinds.get(kind)?.manifest.skills.clone() else {
            // ADR-0155 point 11 (t-2983): an adapter in the mesh (every one, when this node has a mesh) of a kind that takes no
            // skills says, at a start or a resume, which skills in its scope it was not given.
            if matches!(launch, SharedLaunch::Fresh) && self.hook.is_some() {
                if let Some(hook) = &self.shared_hook {
                    hook(id, project, kind, false, None);
                }
            }
            return None;
        };
        sk.env.as_ref()?;
        let dir = match launch {
            SharedLaunch::Fresh => {
                let given = self.shared_hook.as_ref()?(
                    id,
                    project,
                    kind,
                    false,
                    self.skills_ask(id, kind),
                )?;
                if given.skills.is_empty() {
                    return None;
                }
                given.skills_dir
            }
            SharedLaunch::Kept => {
                if let Some(hook) = &self.restart_shared_hook {
                    hook(id, project, kind, Some(sk.layout));
                }
                let (_, dir) = self.kept_shared_hook.as_ref()?(id, Some(sk.layout));
                let filled =
                    std::fs::read_dir(dir.join("skills")).is_ok_and(|mut d| d.next().is_some());
                if !filled {
                    return None;
                }
                dir
            }
        };
        let Some(env) = agora_adapters::inject::skills_env(&sk, &dir) else {
            // Operational log, not UI text: a variable set to a mangled path would name another folder.
            crate::log_line!(
                "shared skills: {} starts without them: its folder's path is not text",
                id.as_str()
            );
            return None;
        };
        Some(AdapterSkills { env, dir })
    }

    /// ADR-0122 Amendment C: before a relaunch of an agent of a kind that takes one MCP file (`[mcp] shared_in_config`), which file its
    /// flag names. The one file outside the worktree is used while it is there after the restart's pruning, with its mesh server made
    /// again from the endpoint the agent has now (a take-up may come from a node started from another place), and the shared servers
    /// still in it. When it is gone, or cannot be read or written again, the flag names the worktree file, so the agent keeps its mesh
    /// server without the shared ones. `kept`: an agent taken up from the holder, whose one file is the one kept for it, found here.
    pub(super) fn relaunch_one_file(
        &self,
        id: &AgentId,
        kind: &str,
        worktree: &Path,
        extras: &mut Extras,
        kept: bool,
    ) {
        let Some(spec) = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.mcp.as_ref())
            .filter(|m| m.shared_in_config)
        else {
            return;
        };
        let Some(one) = extras.one_file.as_mut() else {
            return;
        };
        if kept {
            let layout = self
                .kinds
                .get(kind)
                .and_then(|k| k.manifest.skills.as_ref().map(|s| s.layout));
            one.file = self.kept_shared_hook.as_ref().and_then(|hook| {
                let (file, _) = hook(id, layout);
                let args =
                    agora_adapters::inject::config_file_args(spec, worktree, &one.endpoint, &file)
                        .ok()?;
                Some((file, args))
            });
        }
        let n = one.worktree_args.len();
        if extras.argv.len() < n {
            return;
        }
        // Both forms expand the same `flag`, so they are as long; one that is not is never spliced in (it would eat or leave a word).
        let renewed = one.file.as_ref().filter(|(file, args)| {
            if args.len() != n {
                return false;
            }
            let Ok(text) = std::fs::read_to_string(file) else {
                return false;
            };
            if serde_json::from_str::<serde_json::Value>(&text).is_err() {
                return false;
            }
            let servers = agora_adapters::inject::servers_from_json(&text);
            let again = agora_adapters::inject::config_json(&one.endpoint, &servers);
            agora_platform::write_private(file, again.as_bytes()).is_ok()
        });
        let args = match renewed {
            Some((file, args)) => {
                if !extras.read.contains(file) {
                    extras.read.push(file.clone());
                }
                args.clone()
            }
            None => {
                if one.file.take().is_some() {
                    // Operational log, not UI text.
                    crate::log_line!(
                        "shared items: {} restarts without its shared servers: its MCP file is gone",
                        id.as_str()
                    );
                }
                one.worktree_args.clone()
            }
        };
        extras.argv.splice(..n, args);
    }

    /// ADR-0122 decision 5: the flags that give a kind with `[mcp] server_flag` the servers its servers' file holds now (the node's own
    /// record, which a restart's hook has pruned and a take-up's hook has kept); none when the kind has no such flag or no file.
    pub(super) fn server_flags_from_file(&self, id: &AgentId, kind: &str) -> Vec<String> {
        let (Some(hook), Some(spec)) = (
            &self.kept_shared_hook,
            self.kinds
                .get(kind)
                .and_then(|k| k.manifest.mcp.as_ref())
                .filter(|m| !m.server_flag.is_empty()),
        ) else {
            return Vec::new();
        };
        let (file, _) = hook(id, None);
        let servers = std::fs::read_to_string(&file)
            .map(|t| agora_adapters::inject::servers_from_json(&t))
            .unwrap_or_default();
        agora_adapters::inject::server_args(spec, &servers).unwrap_or_default()
    }

    pub fn set_launch_hook(&mut self, hook: LaunchHook) {
        self.hook = Some(hook);
    }

    /// The confinement of one agent of `kind`: the node's policy plus what the kind's manifest asks, if the owner trusts that kind.
    pub(super) fn sandbox_for(
        &self,
        project: &str,
        kind: &str,
        worktree: &Path,
        program: &str,
    ) -> Option<agora_platform::Sandbox> {
        let needs = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.sandbox.as_ref());
        self.sandbox
            .for_agent(project, kind)
            .profile(kind, needs, worktree, program)
    }

    /// The confinement of one adapter agent of `kind` ([`Self::sandbox_for`]), refused as a terminal agent's is
    /// ([`Self::refuse_reachable`]): an adapter and the agent below it run with exactly this profile. #933: with the launch's generated
    /// Git file, which the caller keeps for as long as the adapter it starts runs (dropping it, as a failed start does, removes it).
    pub(super) fn adapter_sandbox(
        &self,
        project: &str,
        kind: &str,
        worktree: &Path,
        program: &str,
        account: Option<&AccountLaunch>,
    ) -> Result<
        (
            Option<agora_platform::Sandbox>,
            Option<crate::gitconfig::LaunchFile>,
        ),
        SupervisorError,
    > {
        self.adapter_sandbox_with(None, project, kind, worktree, program, account, None)
    }

    /// [`Self::adapter_sandbox`] for a launch that is given shared skills (M8.4): their folder is one more read, checked with the rest.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn adapter_sandbox_with(
        &self,
        id: Option<&AgentId>,
        project: &str,
        kind: &str,
        worktree: &Path,
        program: &str,
        account: Option<&AccountLaunch>,
        skills: Option<&AdapterSkills>,
    ) -> Result<
        (
            Option<agora_platform::Sandbox>,
            Option<crate::gitconfig::LaunchFile>,
        ),
        SupervisorError,
    > {
        let temp = crate::sandbox::TempBefore::of(worktree);
        let mut profile = self.sandbox_for(project, kind, worktree, program);
        let mut file = None;
        if let Some(p) = &mut profile {
            grant_account(p, account);
            if let Some(id) = id {
                self.grant_attachments(id, p);
                self.grant_job_logs(id, p);
            }
            // M8.4: the shared skills folder, read only, as a terminal agent's (the node's own choice, reopened below its closed
            // folders on macOS); checked with every other grant below.
            if let Some(s) = skills {
                p.read.push(s.dir.clone());
                p.node_reads.push(s.dir.clone());
            }
            // A refused start takes back the agent's private temp folder this profile made (follow-ups, agent-67 2026-12-07).
            self.refuse_reachable(project, kind, p)
                .inspect_err(|_| temp.take_back())?;
            p.git_config = self.sandbox.for_agent(project, kind).git_config(p);
            crate::gitconfig::grant_companions(p);
            file = p.git_config.clone().map(crate::gitconfig::LaunchFile::new);
        }
        Ok((profile, file))
    }

    /// ADR-0169 decision 4 (t-6004 S4b-2) and its Amendment E, ADR-0197: the confinement a flow's check, or a job, gets in agent `id`'s
    /// checkout: the agent's own, by the level its current launch was recorded with, and only while this node's setting now is that same
    /// level (the narrower of the two). A run taken up from the holder has no level in this node's memory; it has the one the session
    /// ledger names (`ledger`: a run and its level, [`crate::ledger::Ledger::launched_level`]), only when that is this very run and a
    /// level this node knows. Nothing else speaks for the level.
    /// `Unconfined`: launched unconfined (`off`), and this node does not confine now. `Confined`: the profile its kind gets in `worktree`
    /// now, refused as a start's is ([`Self::refuse_reachable`]), with its own Git file (kept by the caller for as long as the check
    /// runs), and none of a launch's additions (an account's folder, the mesh socket, shared skills), so it is never wider than the
    /// agent's. `Refused`: no level known for this launch, a level now that is not the launch's (either way: an agent launched unconfined
    /// under a node that confines now too), no program for the kind, or a profile this machine refuses; the check is then refused
    /// (`confinement`), never run unconfined in its place. Called under the caller's supervisor lock: it builds a profile (a few
    /// milliseconds), once per check. The ledger is asked before that lock is taken.
    pub(crate) fn check_confinement(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        worktree: &Path,
        ledger: Option<([u8; 16], String)>,
    ) -> CheckConfinement {
        let launched = self
            .launched_levels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .copied()
            .or_else(|| {
                let (run, level) = ledger?;
                (self.run_of(id)? == run).then_some(())?;
                ["off", "worktree", "worktree-offline"]
                    .into_iter()
                    .find(|n| *n == level)
            });
        self.check_confinement_as(launched, project, kind, worktree)
    }

    /// The run `id` runs now, as this node told it.
    pub(crate) fn run_of(&self, id: &AgentId) -> Option<[u8; 16]> {
        self.agents
            .get(id)
            .and_then(|e| e.run_id)
            .or_else(|| self.adapters.get(id).and_then(|e| e.run_id))
    }

    /// The confinement check for a run launched at `launched` (`None`: not known, refused).
    fn check_confinement_as(
        &self,
        launched: Option<&str>,
        project: &str,
        kind: &str,
        worktree: &Path,
    ) -> CheckConfinement {
        let Some(launched) = launched else {
            return CheckConfinement::Refused;
        };
        // The narrower of the launch and now: the level the agent was launched with and the one this node sets now must be the
        // same, so a check never runs wider than either (an agent launched unconfined, under a node that confines now, is refused).
        let sb = self.sandbox.for_agent(project, kind);
        if sb.level.name() != launched {
            return CheckConfinement::Refused;
        }
        if sb.level == crate::sandbox::Level::Off {
            return CheckConfinement::Unconfined;
        }
        let Some(m) = self.kinds.get(kind).map(|k| &k.manifest) else {
            return CheckConfinement::Refused;
        };
        let first = m
            .process
            .launch
            .first()
            .or_else(|| {
                m.structured
                    .as_ref()
                    .and_then(|s| s.acp.as_ref())
                    .and_then(|a| a.argv.first())
            })
            .or_else(|| m.adapter.as_ref().and_then(|a| a.command.first()));
        let Some(first) = first else {
            return CheckConfinement::Refused;
        };
        // As a start finds it (`launch_program`): the kind's own install folders, then the node's PATH.
        let dirs = crate::manifests::install_dirs(m, &self.sandbox.node_paths());
        let program =
            crate::doctor::start_program_with(&agora_adapters::package::agora_home(), first, &dirs);
        let Some(mut profile) = self.sandbox_for(project, kind, worktree, &program) else {
            return CheckConfinement::Refused;
        };
        if self.refuse_reachable(project, kind, &mut profile).is_err() {
            return CheckConfinement::Refused;
        }
        profile.git_config = sb.git_config(&profile);
        crate::gitconfig::grant_companions(&mut profile);
        let file = profile
            .git_config
            .clone()
            .map(crate::gitconfig::LaunchFile::new);
        CheckConfinement::Confined(Box::new(profile), file)
    }

    /// ADR-0197 (t-11275): a confined agent reads its own jobs' logs: `<data>/jobs/<agent>/` only, made by the node as its
    /// attachments' folder is (`0700`, never through a link), never another agent's or the node's kept queue. Nothing while this node
    /// runs no jobs; a folder that cannot be made is no grant (the agent then reads its jobs' tails only).
    pub(crate) fn grant_job_logs(&self, id: &AgentId, profile: &mut agora_platform::Sandbox) {
        let Some(data) = &self.jobs_data else {
            return;
        };
        if let Ok(dir) =
            crate::jobs::run::agent_folder(data, id.as_str()).and_then(|d| d.real_path())
        {
            profile.read.push(dir.clone());
            profile.node_reads.push(dir);
        }
    }

    pub(super) fn grant_attachments(&self, id: &AgentId, profile: &mut agora_platform::Sandbox) {
        let Some(data) = &self.attachments_data else {
            return;
        };
        // ADR-0199: only the node-created folder for this agent. Keep ordinary starts working on a read-only disk.
        if let Ok(dir) = crate::attachments::folder(data, id.as_str())
            .and_then(|d| d.real_path().map_err(Into::into))
        {
            profile.read.push(dir.clone());
            profile.node_reads.push(dir);
        }
    }

    /// t-11636 slice 5b: [`Self::grant_job_logs`] for a look at what a launch grants: the folder only when it is there, never made.
    pub(super) fn grant_job_logs_there(&self, id: &AgentId, profile: &mut agora_platform::Sandbox) {
        let Some(data) = &self.jobs_data else {
            return;
        };
        if let Ok(dir) =
            crate::jobs::run::existing_agent_folder(data, id.as_str()).and_then(|d| d.real_path())
        {
            profile.read.push(dir.clone());
            profile.node_reads.push(dir);
        }
    }

    /// t-11636 slice 5b: [`Self::grant_attachments`] for a look at what a launch grants: the folder only when it is there, never made.
    pub(super) fn grant_attachments_there(
        &self,
        id: &AgentId,
        profile: &mut agora_platform::Sandbox,
    ) {
        let Some(data) = &self.attachments_data else {
            return;
        };
        if let Ok(dir) = crate::attachments::existing_folder(data, id.as_str())
            .and_then(|d| d.real_path().map_err(Into::into))
        {
            profile.read.push(dir.clone());
            profile.node_reads.push(dir);
        }
    }

    /// ADR-0082, decision 4: where the node requires its control token, the file must lie outside every folder the agent may read or
    /// write, because Landlock cannot say "except" (`Sandbox::deny` is ignored there). ADR-0084: the same for the folder of stored
    /// secrets (only once it holds one, or cannot be read): a grant that reaches it would hand a confined agent every secret in it. #1114: and, where
    /// `Sandbox::deny` is ignored, for every path the node keeps closed to agents. Refused, never started. #1150: the paths checked are
    /// handed to the platform (`Sandbox::closed`, with `link_ok` as `Sandbox::closed_links_ok`, #1146), which checks each grant again
    /// as it opens it for the kernel.
    pub(super) fn refuse_reachable(
        &self,
        project: &str,
        kind: &str,
        profile: &mut agora_platform::Sandbox,
    ) -> Result<(), SupervisorError> {
        let sb = self.sandbox.for_agent(project, kind);
        let mut closed = sb.closed_paths();
        if sb.token_reachable(profile) {
            return Err(SupervisorError::SandboxRefused(
                kind.to_string(),
                sb.level.name(),
                "control_token_reachable",
            ));
        }
        if let Some(store) = self.credentials.store() {
            // One that cannot be read counts as holding some: "cannot tell" refuses.
            if store.stored().may_hold_any() {
                if sb.path_reachable(store.dir(), profile) {
                    return Err(SupervisorError::SandboxRefused(
                        kind.to_string(),
                        sb.level.name(),
                        "secrets_reachable",
                    ));
                }
                if agora_platform::PROTECTED_PATHS_BY_REFUSAL {
                    closed.push(store.dir().to_path_buf());
                }
            }
        }
        // #1114: the same for every path of the node's own (its data folder with the secrets, the ledger and the transcripts, its
        // manifests, its socket folder) where only a refusal keeps them closed (Linux). Checked last, so the two above keep their reason.
        if sb.protected_reachable(profile).is_some() {
            return Err(SupervisorError::SandboxRefused(
                kind.to_string(),
                sb.level.name(),
                "protected_path_reachable",
            ));
        }
        // #1146: and the folders below them a user's own link may lead into, as the node's check allows.
        if !closed.is_empty() {
            profile.closed_links_ok = sb.link_ok.clone();
        }
        profile.closed = closed;
        Ok(())
    }

    /// With confinement on, a launch in a folder that would make the confinement meaningless is refused before anything starts.
    pub(crate) fn refuse_protected(
        &self,
        project: &str,
        kind: &str,
        selected: &Path,
        worktree_root: &Path,
    ) -> Result<(), SupervisorError> {
        if self.sandbox.level_for(project, kind) == crate::sandbox::Level::Off {
            return Ok(());
        }
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let worktrees = canon(worktree_root);
        let node_home = worktrees
            .parent()
            .map_or_else(|| worktrees.clone(), Path::to_path_buf);
        let home = crate::usage_files::home_dir().map(|h| canon(&h));
        if crate::sandbox::refused_directory(
            &canon(selected),
            home.as_deref(),
            &node_home,
            &worktrees,
        ) {
            return Err(SupervisorError::ProtectedDirectory);
        }
        Ok(())
    }

    /// Sets how agents are confined (ADR-0047); the default is not at all.
    pub fn set_sandbox(&mut self, sandbox: impl Into<crate::sandbox::Sandboxes>) {
        self.sandbox = sandbox.into();
    }

    /// Installs the hook that undoes the launch hook when a start fails after it ran.
    pub fn set_abort_hook(&mut self, hook: AbortHook) {
        self.abort_hook = Some(hook);
    }

    /// t-6465: installs the hook told of every terminal agent's process as it is spawned.
    pub fn set_process_hook(&mut self, hook: ProcessHook) {
        self.process_hook = Some(hook);
    }

    /// t-10311: installs the hook told of a forked resume or restart just before its spawn.
    pub fn set_fork_hook(&mut self, hook: ForkHook) {
        self.fork_hook = Some(hook);
    }

    /// Tests: how long a tick's restarts may look for forked sessions' conversations, so a machine that stalls does not decide it.
    #[doc(hidden)]
    pub fn set_fork_look(&mut self, look: Duration) {
        self.fork_look = look;
    }

    /// Lets go of the launch and abort hooks, for a node that has stopped: they hold the node's mesh, which holds what holds this
    /// supervisor, so in a process that goes on (a test, an embedding) the mesh, and the agents' endpoints it locks, would never be
    /// let go otherwise.
    pub fn clear_hooks(&mut self) {
        self.hook = None;
        self.abort_hook = None;
        self.run_hook = None;
        self.process_hook = None;
        self.fork_hook = None;
    }
}

/// M8.4: how an adapter launch takes the owner's shared skills ([`Supervisor::adapter_skills`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SharedLaunch {
    /// A new launch (a start, a resume): given anew.
    Fresh,
    /// The same agent's process started again (a restart after a crash or a take-up): what it was given, pruned.
    Kept,
}

/// M8.4: the shared skills of one adapter launch: the variable naming the folder, and the folder a confined process may read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AdapterSkills {
    pub(super) env: (String, String),
    pub(super) dir: PathBuf,
}

impl AdapterSkills {
    /// The adapter's variables for this launch with the skills variable added (the manifest refuses a kind that sets it itself).
    pub(super) fn add_to(
        skills: Option<&Self>,
        mut env: Vec<(String, String)>,
    ) -> Vec<(String, String)> {
        env.extend(skills.map(|s| s.env.clone()));
        env
    }
}

fn session_hook_commands(text: &str) -> Result<Vec<String>, SupervisorError> {
    let settings: serde_json::Value =
        serde_json::from_str(text).map_err(|e| SupervisorError::Spawn(format!("hooks: {e}")))?;
    Ok(settings["hooks"]["SessionStart"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["hooks"][0]["command"].as_str().map(str::to_owned))
        .collect())
}

/// ADR-0091 step 4: the person's own status line command, from the user-level settings file `[status_line]` names (the folder in its
/// environment variable as this node sees it, else its `config_dir`, `~/` being the home folder). Only a plain file of at most 1 MiB is
/// read; a project's settings never are. `None` when there is no such file or no status line command in it.
fn own_status_line(
    spec: &agora_adapters::manifest::StatusLineSpec,
) -> Option<agora_adapters::inject::OwnStatusLine> {
    let file = spec.user_settings.as_deref()?;
    let from_env = spec
        .config_dir_env
        .as_deref()
        .and_then(std::env::var_os)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let dir = from_env.or_else(|| {
        let d = spec.config_dir.as_deref()?;
        match d.strip_prefix("~/") {
            Some(rest) => Some(crate::usage_files::home_dir()?.join(rest)),
            None => Some(PathBuf::from(d)),
        }
    })?;
    let path = dir.join(file);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    agora_adapters::inject::own_status_line(&std::fs::read_to_string(&path).ok()?)
}

/// ADR-0134: an account a launch uses: its configuration variable, its folder and its id.
pub(super) type AccountLaunch = (String, std::path::PathBuf, String);

/// The identity a taken-up agent's endpoint admits ([`Supervisor::adopt_held`]). t-11636 slice 5b (agent-249's condition 1 of the 5b
/// design): a kept agent's own SID, read from its token (`kept_sid`), whatever the node's level now: its token holds that SID, so its
/// endpoint admits it as before the restart, and a restart of it runs under it again. Whether the agent counts as confined is the
/// check's, after the take-up. Otherwise as before: none for a kind the node does not confine, else a fresh one (`fresh`), which only
/// a confined restart of it runs under. No SID is read for a kind the node confines no more (`Supervisor::kept_agent_sid` needs its
/// profile now): its endpoint then admits none of a confined agent's, so it is off the mesh until its next restart, which runs
/// unconfined (agent-249's S3: a lost function, never a wider one).
pub(super) fn take_up_identity(
    kept_sid: Option<String>,
    level_off: bool,
    fresh: impl FnOnce() -> Option<String>,
) -> Option<String> {
    match kept_sid {
        Some(sid) => Some(sid),
        None if level_off => None,
        None => fresh(),
    }
}

/// ADR-0134 Amendment A, point 2: a confined launch with an account gets read and write on that account's folder and nothing else of
/// the accounts: on Linux one more write path (checked as any grant); on macOS a write, reopened after the deny on the node's home (the
/// last matching rule wins), as the agent's worktree is; on Windows an entry for the agent's SID, in the confinement ledger as every
/// write grant is.
pub(super) fn grant_account(
    profile: &mut agora_platform::Sandbox,
    account: Option<&AccountLaunch>,
) {
    if let Some((_, root, _)) = account {
        profile.write.push(root.clone());
        profile.reopen.push(root.clone());
    }
}

/// t-5903: a start's worktree, made without the supervisor's lock (`git worktree add` is about half of a start): the workspaces' room,
/// a folder only the person may open, the worktree and its record.
pub(crate) fn make_start_worktree(
    workspaces: Option<&crate::workspaces::Workspaces>,
    checkout: &Path,
    worktree: &Path,
    branch: &str,
    base: Option<&str>,
    // ADR-0064 decision 6 (t-6763): how long a start over the cap waits for the node's clean-up pass before it is refused. Zero when
    // the caller holds the supervisor's lock, which that pass needs, and for a separate worktree's AgentLaunch (t-10623: made without
    // the lock now, it keeps the answer it had under it: refused at once).
    clean_wait: Duration,
) -> Result<git::StartWorktree, SupervisorError> {
    if let Some(w) = workspaces {
        w.room_after_clean(clean_wait)
            .map_err(|(resource, limit)| SupervisorError::ResourceLimit { resource, limit })?;
    }
    // t-5219 F2560: a worktree is a copy of the person's project, so it is made only in a folder that is the person's only (made
    // 0700 when missing, closed when an older version left it open). A folder of another user's (or one that cannot be opened
    // to check) is refused where that answer is exact: what is put there that user can read and change. Elsewhere (Windows, see
    // `PRIVATE_DIR_OWNER_IS_EXACT`) it is said in the log, as a link is (a home kept on another disk), and the start goes on.
    if let Some(root) = worktree.parent() {
        match agora_platform::ensure_private_dir(root) {
            Err(e)
                if agora_platform::PRIVATE_DIR_OWNER_IS_EXACT
                    && e.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                return Err(SupervisorError::WorktreesNotOwned);
            }
            Err(e) => crate::log_line!("{}: not closed to other users: {e}", root.display()),
            Ok(()) => {}
        }
    }
    let created = git::create_start_worktree(checkout, worktree, branch, base)?;
    if let Some(w) = workspaces {
        w.record_made(worktree, checkout, branch, crate::grants::now_ms());
    }
    Ok(created)
}

/// Gives back a start's worktree after the start failed, and its record; without the supervisor's lock where it can (t-5903).
pub(crate) fn give_back_worktree(
    workspaces: Option<&crate::workspaces::Workspaces>,
    created: git::StartWorktree,
) {
    let path = created.path().to_path_buf();
    let _ = created.rollback();
    if let Some(w) = workspaces {
        w.forget(&path);
    }
}

/// ADR-0169 decision 4 (t-6004 S4b-2): the confinement a flow's check gets ([`Supervisor::check_confinement`]).
#[derive(Debug)]
pub enum CheckConfinement {
    /// The agent was launched unconfined, so its check runs unconfined too.
    Unconfined,
    /// The agent's kind's profile in its checkout, with its Git file (kept for as long as the check runs).
    Confined(
        Box<agora_platform::Sandbox>,
        Option<crate::gitconfig::LaunchFile>,
    ),
    /// Not known or not buildable now: the check is refused (`confinement`).
    Refused,
}
