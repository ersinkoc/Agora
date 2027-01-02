//! The node's policy file: what this machine allows, read and checked.

use super::*;

/// Name of the node's policy file in its data directory (written by the machine's owner; the hub cannot change it).
pub const POLICY_FILE: &str = "policy";

/// What the owner allows on this node. A missing file allows the defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// Messages may cross to and from agents on other nodes (`mesh.remote`, default true; ADR-0031).
    pub mesh_remote: bool,
    /// Exact local agent ids whose Stop hook may ask for a task checkpoint. Empty by default.
    pub stop_progress: std::collections::BTreeSet<String>,
    /// Agents on other machines may ask this node to start helpers (`mesh.remote_helpers`, default true; ADR-0119), only while
    /// `mesh.remote` is on too. Each start still needs a person's signed decision here, or a standing grant one created.
    pub remote_helpers: bool,
    /// Agents may see every machine and agent of the hub (`mesh.fleet`, default true; ADR-0112): the node offers `machines_list` and
    /// `agents_list {scope: "hub"}` and asks the hub for its view only when this allows it.
    pub mesh_fleet: bool,
    /// Projects explicitly opted into a node-local Review board (ADR-0125 Amendment A).
    pub local_review_projects: std::collections::BTreeSet<String>,
    /// An idle agent here may ask the hub for the next task the owner marked (`mesh.take_next`, default false; ADR-0131). Only the word
    /// `true` turns it on; the hub's settings decide too.
    pub take_next: bool,
    /// ADR-0156 decision 1: whether this machine's plan-limit readings may go into any project's view (`quota.share_to_projects = true |
    /// false`, default false). Only `true` (or `on`) turns it on; any other value, and an unreadable file, keep it off and a value it
    /// does not understand is a line not understood: the hub can never widen it, and a typo never does.
    pub quota_share_to_projects: bool,
    /// ADR-0156 slice 3 (t-3205 S4b): whether a task handed on to an agent here may fetch the holder's checkpoint its checkout lacks,
    /// from that checkout's own remote (`task.checkpoint_fetch = on | off`, default off). Only `on` (or `true`) turns it on; any other
    /// value, and an unreadable file, keep it off and a value it does not understand is a line not understood: the hub can never widen
    /// it, and a typo never does.
    pub checkpoint_fetch: bool,
    /// ADR-0117 Amendment A (step 6, S2): whether this machine keeps the signed detection-rule list a release or its hub brings, and
    /// lays its newer rule sections over the built-in kinds (`manifests.updates = on | off`, default off). Only `on` (or `true`) turns
    /// it on; any other value, and an unreadable file, keep it off and a value it does not understand is a line not understood: the
    /// hub can never widen it, and a typo never does. `crate::manifests::rule_updates` is the one place that reads it.
    pub manifest_updates: bool,
    /// ADR-0155 slice 2 (t-2128): whether this machine takes tasks a project's leader gives under the owner's grant
    /// (`team.leader_give = off | same_machine | other_machines`, default `same_machine`): `off` refuses every leader give,
    /// `same_machine` only those of a leader on this machine, `other_machines` those of a leader on another machine too. A value it does
    /// not understand, and an unreadable file, are `off`: the hub can never widen it, and a typo never does.
    pub leader_give: LeaderGive,
    /// ADR-0169 decision 6 (t-6003): whether this machine takes part in the project flows the owner enables
    /// (`flow = off | give | give_and_check`, default `off`): `give` lets a flow's gives reach this machine's agents, `give_and_check`
    /// also runs its checks here. A value it does not understand, and an unreadable file, are `off`: the hub can never widen it, and a
    /// typo never does.
    pub flow: FlowPolicy,
    /// ADR-0197 (t-11275): the owner's job runner (`jobs = on | off`, off by default: the maintainer's word, 2026-12-20). Only the owner
    /// writes this file; no hub command and no window setting does.
    pub jobs: JobsPolicy,
    /// ADR-0028 Amendment A: a single approval decision must be signed over `agora-approval-v2`, which binds the action and the detail
    /// the person read (`approvals.signed_detail = required`; `optional`, the default, also takes `agora-approval-v1`). Any other value,
    /// and an unreadable file, require it: a typo never widens.
    pub signed_detail_required: bool,
    /// ADR-0147: whether an idle agent here is told when mesh messages wait for it (`mesh.tell_idle = true | false | "<kind>, ..."`,
    /// default off since Amendment C; on, only agents another agent started or running a dispatched task, after their first turn). A value it does not understand, or an unreadable policy file, switches it off: the notice is input the agent did not
    /// type, so a typo never widens.
    pub tell_idle: crate::mesh_notice::TellIdle,
    /// ADR-0167: whether the owner may enroll a running structured agent here in Mesh standby (`mesh.standby = on | off`, default
    /// on: each enrollment is the owner's own opt-in for one run, see `crate::mesh_standby`). Any other value, and an unreadable
    /// file, are off and drop every enrollment: a typo never widens.
    pub mesh_standby: bool,
    /// ADR-0167 Amendment A: the owner's consent to wake this machine's terminal agents without a per-run enrollment
    /// (`mesh.wake_terminal = off | leader | any`, default `leader`: items addressed to the agent by its project's bound leader). Any
    /// other value, and an unreadable file, are off: a typo never widens. Off too while `mesh.standby` is off.
    pub wake_terminal: crate::mesh_notice::WakeTerminal,
    /// t-15546 (ADR-0167): how long nobody may have typed in a terminal before a wake is typed there (`mesh.wake_quiet = 2m`; `s`, `m`
    /// or `h`, from `30s` to `1h`), and how many wakes one run gets in an hour (`mesh.wakes_per_hour = 20`, 1 to 60). Any other value is
    /// a line not understood and leaves the number of a file without the line.
    pub wake_quiet: std::time::Duration,
    pub wakes_per_hour: usize,
    /// ADR-0167 Amendment D: whether, while `mesh.wake_terminal` is `leader`, an agent at work here is told in its running turn that
    /// another agent than the leader wrote to it (`mesh.peer_mail = on | off`, default on). Any other value, and an unreadable file,
    /// are off.
    pub peer_mail: bool,
    /// ADR-0167 Amendment B (t-6322): the owner's consent to resume an agent of this machine whose run ended by itself when a direct
    /// item comes for it (`mesh.wake_resume = off | leader | any`, default `leader`: an item from its project's bound leader). Any
    /// other value, and an unreadable file, are off: a typo never widens.
    pub wake_resume: crate::mesh_notice::WakeTerminal,
    /// Routed commands that need a user-signed grant (`signed_commands = a, b*`; ADR-0041). Empty: none do.
    pub signed_commands: crate::grants::SignedCommands,
    /// ADR-0122: whether this node gives its agents the owner's shared skills and MCP servers (`share.items = off` gives none), and
    /// the only programs a shared MCP server may run here (`share.mcp_commands = npx, uvx`; unset: any).
    pub share: crate::shared_items::SharePolicy,
    /// How agents are confined (`sandbox`, `sandbox.read`, `sandbox.write`; ADR-0047), and the lines per project and per kind
    /// (`sandbox.project.<id>`, `sandbox.kind.<kind>`; decision 1) that only raise it. Default: not at all.
    pub sandbox: crate::sandbox::Sandboxes,
    /// What each trusted device may sign (`device.<id>.projects = a, b`; ADR-0049). A device not named is not limited.
    pub device_projects: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    /// Whether an agent may start with a launch option that skips permissions (`skip_permissions = forbid | allow | confined_only`;
    /// ADR-0059). Default: allow.
    pub skip_permissions: crate::launch_options::SkipPermissions,
    /// Lines of an existing policy file the node did not understand (`unreadable` when the file could not be read). Any of them sets
    /// `skip_permissions` to `forbid`: a typo (`skip_permission = forbid`) must never leave the default `allow` in place.
    pub problems: Vec<String>,
    /// Where each entry of `problems` stands in the file: the line's number from 1 and its setting, never its value
    /// (`None`: no `=`, or what stands before it is no setting's name and may be a secret, as in `token abc==`).
    pub problem_locs: Vec<(usize, Option<String>)>,
    /// Why the node cannot read its `signed_commands` line, when it cannot: then it gates every command that changes something
    /// ([`SignedCommands::team_default`](crate::grants::SignedCommands::team_default)), as it takes the stricter reading of every key
    /// it cannot read (threat model T1).
    pub signed_unread: Option<SignedUnread>,
    /// What happens to interrupted agents after the node starts (`resume`, `resume.kinds`, `resume.folders`; ADR-0060).
    pub resume: ResumePolicy,
    /// Whether the file browser and the review screen show secret files (`files.show_secret = true`; ADR-0080). Default: no. Only the
    /// word `true` turns it on.
    pub show_secret: bool,
    /// ADR-0084: which stored secrets (or environment variables) of the node an agent of a kind receives
    /// (`credentials.<kind> = NAME, ...`). Only the owner's policy file sets it; a line that is malformed lists nothing.
    pub credentials: std::collections::BTreeMap<String, Vec<String>>,
    /// ADR-0084: the kinds whose `credentials.<kind>` line was malformed (and so passes nothing), for `agora doctor`.
    pub credentials_malformed: Vec<String>,
    /// ADR-0092 (#1133): whether the ACP registry's kinds are offered here (`agents.registry = on | off`, default on) and which of
    /// them are not (`agents.registry.deny = registry-a, registry-b`). A value other than `on` or `off` switches them off: a typo never
    /// widens. An unreadable policy file switches them off too.
    pub registry: crate::manifests::RegistryPolicy,
    /// ADR-0142 item 9: whether a person may install an agent program on this machine from the window (`agents.install = on | off`,
    /// default on; it is offered only once the owner added a signed list with `agora agent source add`). A value other than `on` or
    /// `off` switches it off, and so does an unreadable policy file.
    pub install_off: bool,
    /// ADR-0166: whether the owner may run an agent's own updater (`claude update`, ...) on this machine from the window
    /// (`agents.self_update = on | off`, default on; `agents.install = off` switches it off too). A value other than `on` or `off`
    /// switches it off, and so does an unreadable policy file.
    pub self_update_off: bool,
    /// ADR-0171: whether a person may make a new folder on this machine from the Start an agent dialog (`files.folder_create = on |
    /// off`, default on). A value other than `on` or `off` switches it off, and so does an unreadable policy file.
    pub folder_create_off: bool,
    /// ADR-0171: whether a person may clone a repository on this machine from the Start an agent dialog (`git.clone = on | off`,
    /// default on). A value other than `on` or `off` switches it off, and so does an unreadable policy file.
    pub git_clone_off: bool,
    /// ADR-0173 (t-5974): whether the node looks for work a shared folder holds too long, tells a one-machine project's leader, and
    /// offers `workspace.held_notice.v1` (`workspace.held_notice = on | off`, default on). A value other than `on` or `off` switches it
    /// off, and so does an unreadable policy file: the event names files of the folder.
    pub held_notice: bool,
    /// ADR-0196 (B): whether an agent's open of an address is offered in the window (`links.open_in = window`, the default), with
    /// `open_url.v1` and `agora open-url` taken, or opened by this machine as before (`here`). `auto` keeps a visible graphical session local. An unknown value
    /// is `here` and a line not understood, and so is an unreadable policy file: an offer sends the address's host and path to the
    /// window, so a typo never starts that. (`auto` comes with the opener shims.)
    pub open_in_window: bool,
    /// ADR-0173 decision 4: how long a changed, unleased path or an unpushed commit waits before it is held
    /// (`workspace.held_after = 2h`; minutes `m` or hours `h`, from `30m` to `24h`, default 2 hours). A value it does not understand
    /// keeps the default and is a line not understood.
    pub held_after_ms: u64,
    /// ADR-0172 decision 5: whether a project's GitHub may be read through this machine's own `gh` login (`github.gh_read = off |
    /// owner`, default `owner`: the machine's own `agora github connect` and the owner's signed connect from the window). A value
    /// other than `off` or `owner` switches it off, and so does an unreadable policy file; the gh bindings stop polling at the next
    /// start.
    pub gh_read_off: bool,
    /// ADR-0019 Amendment D (t-6297): whether the owner may restart this machine's Agora from the window with a signed decision
    /// (`node.restart = on | off`, default on). A value other than `on` or `off` switches it off, and so does an unreadable policy file:
    /// a typo never widens.
    pub restart_off: bool,
    /// ADR-0067 Amendment A3 (t-6760): whether the owner may turn Tailscale access on or off on this machine from the window with a signed
    /// request (`remote.from_window = on | off`, default on; it matters only on the machine the hub runs on). A value other than `on`
    /// or `off` switches it off, and so does an unreadable policy file: a typo never widens.
    pub remote_from_window_off: bool,
    /// ADR-0118: whether a terminal agent with hooks may report its own state (`agents.self_report = on | off`, default on). A value
    /// other than `on` or `off` switches it off, and so does an unreadable policy file.
    pub self_report: bool,
    /// ADR-0213: whether an agent whose tool asks before each call of the mesh server may read and send messages without that question
    /// (`mesh.unasked_tools = off | messages`, default off). Anything else is off and a line not understood.
    pub unasked_tools: bool,
    /// ADR-0019 Amendment A decision 7: this node follows the preview channel (`update.channel = preview`); anything else, a typo
    /// included, is the stable channel (a typo never widens).
    pub update_preview: bool,
    /// ADR-0019 Amendment A decision 4: whether this node updates itself from its hub without a person's decision
    /// (`update.auto = off | stable | preview`, default off; a typo or an unreadable file is off).
    pub update_auto: UpdateAuto,
    /// ADR-0089 decision 2: how much of each structured agent's chat history the node keeps on its disk (`chat.history_max_bytes`,
    /// at most the default 32 MiB, 0 for none) and for how long after it was last written (`chat.history_days`, at most the default 30).
    pub history: crate::transcript::Limits,
    /// ADR-0064: the workspace clean-up (`workspaces.clean = auto | off`, `workspaces.grace_hours`, `workspaces.max_gb`,
    /// `workspaces.min_free_gb`, `workspaces.build_output`).
    pub workspaces: crate::workspaces::Settings,
    /// ADR-0088 decision 3: the preview ports below 1024 the owner allows and the ones never forwarded (`preview.privileged_ports`,
    /// `preview.denied_ports`).
    pub preview_ports: crate::preview::PortPolicy,
}

/// ADR-0060: `resume = ask | auto`. `ask` (the default, and any other value) offers Resume in the window and does nothing by itself;
/// `auto` resumes, as the node starts, the interrupted agents that can continue their own session, of a kind in `resume.kinds`, in a
/// folder at or below one in `resume.folders`. Both lists must name something: `auto` with an empty list resumes nothing.
/// ADR-0062 item 4: a `resume` line always wins over `agora node run --resume auto`: `ask` (or any word but `auto`) stops it, and
/// `auto` keeps it to the kinds and folders listed. Only a policy without a `resume` line leaves the choice to the flag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumePolicy {
    /// The policy file has a `resume` line.
    pub set: bool,
    pub auto: bool,
    pub kinds: Vec<String>,
    /// The policy file has a `resume.kinds` line (even an empty one): then `kinds` is exactly what the owner listed. Without one,
    /// the structured kinds stand in for it (ADR-0093 decision 5, [`ResumePolicy::covers_or_default`]).
    pub kinds_set: bool,
    pub folders: Vec<PathBuf>,
    /// ADR-0060 Amendment A: `resume.continue = off` (or any word but `on`) keeps the node from giving a working agent its one "carry
    /// on" message after an automatic resume. On by default, wherever automatic resume is on. Only the owner's policy file sets it.
    pub no_carry_on: bool,
    /// ADR-0210: `resume.after_pause = off` (or any word but `on`): paused agents never go on by themselves after a restart, whatever a
    /// window asks. A person can still bring them back.
    pub no_after_pause: bool,
    /// ADR-0060 Amendment B: disable replay of explicit launch options on a cold resume.
    pub no_restore_permissions: bool,
}

impl ResumePolicy {
    /// Whether `auto` covers an agent of `kind` in `folder`, by the kinds the owner listed.
    pub fn covers(&self, kind: &str, folder: &Path) -> bool {
        self.covers_or_default(kind, folder, &[])
    }

    /// ADR-0093 decision 5: as [`Self::covers`], but a policy with no `resume.kinds` line covers the `structured` kinds (the ones whose
    /// manifest has `[structured.acp]`), so the owner's file needs no hand edit for them. A `resume.kinds` line, empty or not, is
    /// exactly the list; the folders still decide where, and `resume = ask` still brings back nothing.
    pub fn covers_or_default(&self, kind: &str, folder: &Path, structured: &[String]) -> bool {
        self.lists(kind, structured) && {
            let folder = real(folder);
            self.folders.iter().any(|f| folder.starts_with(real(f)))
        }
    }

    /// Whether `auto` covers agents of `kind` in some folder: asked first, as it needs nothing from the disk.
    fn lists(&self, kind: &str, structured: &[String]) -> bool {
        let listed: &[String] = if self.kinds_set {
            &self.kinds
        } else {
            structured
        };
        self.auto && listed.iter().any(|k| k == kind)
    }

    /// [`Self::covers_or_default`] with folders asked about before ([`Self::real_folders`]); `None` when the system gave no answer for
    /// this one. A listed folder without an answer stands as it is written.
    pub(super) fn covers_in(
        &self,
        kind: &str,
        folder: &Path,
        structured: &[String],
        real: &RealFolders,
    ) -> Option<bool> {
        if !self.lists(kind, structured) {
            return Some(false);
        }
        let folder = real.0.get(folder)?;
        Some(
            self.folders
                .iter()
                .any(|f| folder.starts_with(real.0.get(f).unwrap_or(f))),
        )
    }

    /// Where the listed folders and those of the `agents` (kind and folder) it may cover really are, each asked of the system on a thread
    /// of its own, for at most [`FOLDERS_WAIT`] altogether: a network drive that is gone may never answer.
    pub(super) fn real_folders<'a>(
        &self,
        agents: impl Iterator<Item = (&'a str, &'a str)>,
        structured: &[String],
    ) -> RealFolders {
        let mut asked: Vec<PathBuf> = agents
            .filter(|(kind, _)| self.lists(kind, structured))
            .map(|(_, folder)| PathBuf::from(folder))
            .collect();
        if asked.is_empty() {
            return RealFolders::default();
        }
        asked.extend(self.folders.iter().cloned());
        asked.sort();
        asked.dedup();
        let answers = crate::git::asked_within(&asked, FOLDERS_WAIT, |p| Ok(real(p)));
        RealFolders(
            asked
                .into_iter()
                .zip(answers)
                .filter_map(|(p, a)| Some((p, a.ok()?)))
                .collect(),
        )
    }
}

/// How long a node's start waits for the folders of the agents it may bring back ([`ResumePolicy::real_folders`]).
const FOLDERS_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The folders that answered, and where each really is.
#[derive(Default)]
pub(super) struct RealFolders(std::collections::HashMap<PathBuf, PathBuf>);

/// `folder` with its links followed, or as it is when it is not there.
fn real(folder: &Path) -> PathBuf {
    agora_platform::canonicalize_plain(folder).unwrap_or_else(|_| folder.to_path_buf())
}

impl Policy {
    /// The routed commands this node gates behind a device-signed grant (ADR-0041), as the node applies them (at its start, and
    /// whenever the `signed_commands` line changes, t-3740): the `signed_commands` line, or, without one, the team default when some
    /// device is limited to projects (ADR-0049), since limited devices only mean something if the commands they could sign are the
    /// ones that need a signature. Empty: none is gated.
    /// With a device limited to projects, typing into a terminal agent (`grants::TERMINAL_INPUT`) stays gated even when the line
    /// leaves it out (ADR-0041 Amendment B, A2): an unsigned command carries no device the node could hold to its projects.
    ///
    /// A `signed_commands` line the node cannot read ([`Self::signed_unread`]) adds every command that changes something to what a
    /// readable line names: a line it cannot read may have meant any set, and a typo never widens.
    pub fn effective_signed_commands(&self) -> crate::grants::SignedCommands {
        let mut signed = if self.device_projects.is_empty() {
            self.signed_commands.clone()
        } else if self.signed_commands.0.is_empty() {
            crate::grants::SignedCommands::team_default()
        } else {
            let mut signed = self.signed_commands.clone();
            if !signed.requires_as(crate::grants::TERMINAL_INPUT[0], true) {
                signed.0.push(crate::grants::TERMINAL_INPUT[0].to_string());
            }
            signed
        };
        if self.signed_unread.is_some() {
            for command in crate::grants::SignedCommands::team_default().0 {
                if !signed.0.contains(&command) {
                    signed.0.push(command);
                }
            }
        }
        signed
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            mesh_remote: true,
            remote_helpers: true,
            mesh_fleet: true,
            local_review_projects: Default::default(),
            take_next: false,
            quota_share_to_projects: false,
            checkpoint_fetch: false,
            manifest_updates: false,
            leader_give: LeaderGive::SameMachine,
            flow: FlowPolicy::Off,
            jobs: JobsPolicy::default(),
            signed_detail_required: false,
            // ADR-0147 Amendment C point 1: off unless the owner turns it on.
            tell_idle: crate::mesh_notice::TellIdle::Off,
            mesh_standby: true,
            stop_progress: Default::default(),
            wake_terminal: crate::mesh_notice::WakeTerminal::Leader,
            wake_quiet: crate::mesh_notice::QUIET,
            wakes_per_hour: crate::mesh_notice::STANDBY_BUDGET,
            peer_mail: true,
            wake_resume: crate::mesh_notice::WakeTerminal::Leader,
            signed_commands: crate::grants::SignedCommands::default(),
            share: crate::shared_items::SharePolicy::default(),
            sandbox: crate::sandbox::Sandboxes::default(),
            device_projects: std::collections::BTreeMap::new(),
            resume: ResumePolicy::default(),
            skip_permissions: crate::launch_options::SkipPermissions::default(),
            show_secret: false,
            credentials: std::collections::BTreeMap::new(),
            credentials_malformed: Vec::new(),
            problems: Vec::new(),
            problem_locs: Vec::new(),
            signed_unread: None,
            registry: crate::manifests::RegistryPolicy::default(),
            install_off: false,
            self_update_off: false,
            folder_create_off: false,
            git_clone_off: false,
            held_notice: true,
            open_in_window: true,
            held_after_ms: agora_core::held::DEFAULT_THRESHOLD_MS,
            gh_read_off: false,
            restart_off: false,
            remote_from_window_off: false,
            self_report: true,
            unasked_tools: false,
            update_preview: false,
            update_auto: UpdateAuto::Off,
            history: crate::transcript::Limits::default(),
            workspaces: crate::workspaces::Settings::default(),
            preview_ports: crate::preview::PortPolicy::default(),
        }
    }
}

/// The `sandbox.read` / `sandbox.write` entries exactly as written, each with its key, so `agora doctor` can say which ones the node
/// drops (relative, `..`, a `~` with no home folder) or cannot use yet (missing). Same line rules as [`read_policy`].
pub fn policy_sandbox_entries(path: &std::path::Path) -> Vec<(&'static str, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = match k.trim() {
            "sandbox.read" => "sandbox.read",
            "sandbox.write" => "sandbox.write",
            "sandbox.sockets" => "sandbox.sockets",
            _ => continue,
        };
        out.extend(
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| (key, s.to_string())),
        );
    }
    out
}

/// Reads `key = value` lines (blank lines and `#` comments skipped). A known key with a value that is not `true` or `false`
/// counts as `false`: a typo must never widen what the node allows. Unknown keys are ignored.
/// Makes one of the node's own folders (its data, its agents' mesh sockets) exist and closes it to every other user (issue #877): the
/// event buffer, the session ledger, `hub-link` and the sockets inside are created under the umask, so on a Mac (every account in
/// group `staff`) or a volume whose default ACL lets other users in (Windows `D:\`) others could read the buffered events and the
/// ledger. An existing folder is closed too, so what an older version left is closed at the next start. On Unix taking the group and
/// other bits off the folder closes everything below it; on Windows the owner-only ACL is passed on to what inherits. Nothing is
/// given to the owner, and a folder reached through a link (a `--data` or `--socket` pointed elsewhere, perhaps at a shared folder),
/// one shared on purpose (sticky or other-writable) or one that cannot be changed (another user's) is written to the node's log and
/// used as it is: the node keeps running its agents (nodes are autonomous).
pub(super) fn private_node_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if let Err(e) = agora_platform::close_to_others(dir) {
        crate::log_line!("{}: not closed to other users: {e}", dir.display());
    }
    Ok(())
}

/// A policy value without the quotes an owner may put around it (`"off"`, `'off'`), and without spaces around it.
pub(super) fn unquote(v: &str) -> &str {
    let v = v.trim();
    v.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(v)
        .trim()
}

/// `update.auto` (ADR-0019 Amendment A decision 4): which releases a node applies from its hub on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UpdateAuto {
    /// Only at a person's signed decision.
    #[default]
    Off,
    Stable,
    Preview,
}

/// Why the node cannot read the `signed_commands` line of its policy ([`Policy::signed_unread`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedUnread {
    /// The policy file is there and cannot be read.
    File,
    /// A `signed_commands` line the node cannot parse: it has no `=`, or a piece of its value is not a command name or pattern.
    Line,
}

impl SignedUnread {
    /// The reason code the node logs at its start.
    pub fn code(self) -> &'static str {
        match self {
            Self::File => "policy.unreadable",
            Self::Line => "policy.signed_commands_unparseable",
        }
    }
}

/// Whether `piece` of a `signed_commands` value is a command name or pattern: `*`, or `[a-z0-9_.-]+` with an optional trailing `*`.
fn signed_pattern(piece: &str) -> bool {
    let name = piece.strip_suffix('*').unwrap_or(piece);
    piece == "*"
        || (!name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b)))
}

pub fn read_policy(path: &std::path::Path) -> Policy {
    let mut p = Policy::default();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        // No file: the defaults, `skip_permissions = allow` included (the maintainer's decision, ADR-0059).
        Err(e) if e.kind() == io::ErrorKind::NotFound => return p,
        Err(_) => {
            p.problems.push("unreadable".into());
            p.skip_permissions = crate::launch_options::SkipPermissions::Forbid;
            // The stricter reading here too: a policy the owner wrote and the node cannot read may say `resume.continue = off`, so no
            // "carry on" message is typed into an agent (ADR-0060 Amendment A).
            p.resume.no_carry_on = true;
            p.resume.no_after_pause = true;
            p.resume.no_restore_permissions = true;
            // ...and may switch the registry's kinds off (#1133), and the agents' own state reports (ADR-0118).
            p.registry.off = true;
            p.install_off = true;
            p.self_update_off = true;
            // ...and may switch off new folders and clones from the window (ADR-0171).
            p.folder_create_off = true;
            p.git_clone_off = true;
            // ...and may switch off the held-work look (ADR-0173).
            p.held_notice = false;
            // ...and keeps opening links here (ADR-0196).
            p.open_in_window = false;
            // ...and may switch off reading GitHub through the machine's own login (ADR-0172).
            p.gh_read_off = true;
            // ...and may switch off a restart from the window (ADR-0019 Amendment D).
            p.restart_off = true;
            // ...and may switch off turning a way in on from the window (ADR-0067 Amendment A3).
            p.remote_from_window_off = true;
            // ...and may require single decisions to name what was read (ADR-0028 Amendment A).
            p.signed_detail_required = true;
            p.self_report = false;
            // ...and may switch off the notices of waiting messages (ADR-0147).
            p.tell_idle = crate::mesh_notice::TellIdle::Off;
            // ...and may switch off Mesh standby (ADR-0167) and the wake of terminal agents (its Amendment A).
            p.mesh_standby = false;
            p.wake_terminal = crate::mesh_notice::WakeTerminal::Off;
            p.peer_mail = false;
            p.wake_resume = crate::mesh_notice::WakeTerminal::Off;
            // ...and may refuse a leader's gives (ADR-0155 slice 2).
            p.leader_give = LeaderGive::Off;
            // ...and takes part in no flow (ADR-0169 decision 6).
            p.flow = FlowPolicy::Off;
            // ...and may deny preview ports (ADR-0088 decision 3).
            p.preview_ports.deny_all = true;
            // ...and may confine any agent (ADR-0047 decision 1, maintainer 2026-11-30): no agent starts, rather than one unconfined.
            p.sandbox = crate::sandbox::Sandboxes::unreadable();
            // ...and may list commands that need a grant (ADR-0041): every one that changes something does.
            p.signed_unread = Some(SignedUnread::File);
            return p;
        }
    };
    policy_of(&text)
}

/// What stands before a line's `=`, when it has the shape of a setting's name and something stands after `=`:
/// lower-case letters, `.`, `_` and `-` (no digits, so token-like names such as `ghp_abc123=` are never echoed), at most 48 bytes.
fn setting_name(before: &str, after: &str) -> Option<String> {
    let name = before.trim();
    (!after.trim().is_empty()
        && !name.is_empty()
        && name.len() <= 48
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b"._-".contains(&b)))
    .then(|| name.to_string())
}

/// The policy `text` says, as [`read_policy`] takes a file it could read (t-3740: the node follows its `signed_commands` line with it,
/// [`crate::grants::Grants::follow_policy`]).
pub fn policy_of(text: &str) -> Policy {
    let mut p = Policy::default();
    // ADR-0047 decision 1: the level of a sandbox line that names no project or a malformed kind holds for every agent, so it is
    // applied after every line (a later `sandbox = <level>` line sets the default, never below it).
    let mut malformed_floor = crate::sandbox::Level::Off;
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let before = p.problems.len();
        let Some((k, v)) = line.split_once('=') else {
            // A `signed_commands` line without `=` (`signed_commands terminal.input`, `signed_commands: files.write`): it may have meant
            // any set, so the node gates everything that changes something (a value it cannot take is the same, below).
            if line
                .split(|c: char| c.is_whitespace() || c == ':')
                .next()
                .is_some_and(|key| key == "signed_commands")
            {
                p.signed_unread = Some(SignedUnread::Line);
            }
            p.problems.push(line.chars().take(80).collect());
            p.problem_locs.push((line_no, None));
            continue;
        };
        {
            match k.trim() {
                "mesh.remote" => p.mesh_remote = v.trim() == "true",
                "mesh.remote_helpers" => p.remote_helpers = v.trim() == "true",
                "mesh.fleet" => p.mesh_fleet = v.trim() == "true",
                "board.local_review" => {
                    let projects = v.split(',').map(unquote).filter(|p| !p.is_empty());
                    for project in projects {
                        if project.len() <= 512 && !project.chars().any(char::is_control) {
                            p.local_review_projects
                                .insert(agora_core::fold_project_id(project).into_owned());
                        } else {
                            p.problems.push(line.chars().take(80).collect());
                        }
                    }
                }
                "update.channel" => match unquote(v) {
                    "preview" => p.update_preview = true,
                    "stable" => p.update_preview = false,
                    _ => {
                        p.update_preview = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "update.auto" => match unquote(v) {
                    "off" => p.update_auto = UpdateAuto::Off,
                    "stable" => p.update_auto = UpdateAuto::Stable,
                    "preview" => p.update_auto = UpdateAuto::Preview,
                    _ => {
                        p.update_auto = UpdateAuto::Off;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "mesh.take_next" => p.take_next = v.trim() == "true",
                "team.leader_give" => {
                    p.leader_give = match unquote(v) {
                        "off" => LeaderGive::Off,
                        "same_machine" => LeaderGive::SameMachine,
                        "other_machines" => LeaderGive::OtherMachines,
                        _ => {
                            p.problems.push(line.chars().take(80).collect());
                            LeaderGive::Off
                        }
                    }
                }
                // ADR-0169 decision 6: anything but the three words keeps it off and is a line not understood.
                "flow" => {
                    p.flow = match unquote(v) {
                        "off" => FlowPolicy::Off,
                        "give" => FlowPolicy::Give,
                        "give_and_check" => FlowPolicy::GiveAndCheck,
                        _ => {
                            p.problems.push(line.chars().take(80).collect());
                            FlowPolicy::Off
                        }
                    }
                }
                // ADR-0156 decision 1: anything but on or off keeps it off (a typo never widens) and is a line not understood.
                "quota.share_to_projects" => match unquote(v) {
                    "true" | "on" => p.quota_share_to_projects = true,
                    "false" | "off" => p.quota_share_to_projects = false,
                    _ => {
                        p.quota_share_to_projects = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0156 slice 3 (t-3205 S4b): anything but on or off keeps it off (a typo never widens) and is a line not understood.
                "task.checkpoint_fetch" => match unquote(v) {
                    "true" | "on" => p.checkpoint_fetch = true,
                    "false" | "off" => p.checkpoint_fetch = false,
                    _ => {
                        p.checkpoint_fetch = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0117 Amendment A: anything but on or off keeps it off (a typo never widens) and is a line not understood.
                "manifests.updates" => match unquote(v) {
                    "true" | "on" => p.manifest_updates = true,
                    "false" | "off" => p.manifest_updates = false,
                    _ => {
                        p.manifest_updates = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0028 Amendment A: `required` or `optional`; anything else requires it (a typo never widens) and is a line not
                // understood.
                "approvals.signed_detail" => match unquote(v) {
                    "required" => p.signed_detail_required = true,
                    "optional" => p.signed_detail_required = false,
                    _ => {
                        p.signed_detail_required = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0147: anything but on, off or a list of kind names keeps it off (a typo never widens) and is a line not understood.
                "mesh.tell_idle" => match crate::mesh_notice::TellIdle::parse(unquote(v)) {
                    Some(t) => p.tell_idle = t,
                    None => {
                        p.tell_idle = crate::mesh_notice::TellIdle::Off;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0167: anything but on or off turns it off (a typo never widens) and is a line not understood.
                "mesh.standby" => match unquote(v) {
                    "on" | "true" => p.mesh_standby = true,
                    "off" | "false" => p.mesh_standby = false,
                    _ => {
                        p.mesh_standby = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0167 Amendment A: anything but off, leader or any turns it off (a typo never widens) and is a line not
                // understood.
                "mesh.stop_progress" => {
                    let ids = unquote(v);
                    p.stop_progress.clear();
                    if ids != "off" {
                        for id in ids.split(',').map(str::trim) {
                            if !id.strip_prefix("agent-").is_some_and(|s| {
                                !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
                            }) {
                                p.stop_progress.clear();
                                p.problems.push(line.chars().take(80).collect());
                                break;
                            }
                            p.stop_progress.insert(id.to_owned());
                        }
                    }
                }
                "mesh.wake_terminal" => match crate::mesh_notice::WakeTerminal::parse(unquote(v)) {
                    Some(w) => p.wake_terminal = w,
                    None => {
                        p.wake_terminal = crate::mesh_notice::WakeTerminal::Off;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "mesh.wake_quiet" => {
                    let set = crate::mesh_notice::parse_wake_quiet(unquote(v));
                    p.wake_quiet = set.unwrap_or(crate::mesh_notice::QUIET);
                    if set.is_none() {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                "mesh.wakes_per_hour" => {
                    let set = crate::mesh_notice::parse_wakes_per_hour(unquote(v));
                    p.wakes_per_hour = set.unwrap_or(crate::mesh_notice::STANDBY_BUDGET);
                    if set.is_none() {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                "mesh.unasked_tools" => {
                    p.unasked_tools = unquote(v) == "messages";
                    if !matches!(unquote(v), "messages" | "off") {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                // ADR-0167 Amendment D: a word it does not know turns it off.
                "mesh.peer_mail" => match unquote(v) {
                    "on" | "true" => p.peer_mail = true,
                    "off" | "false" => p.peer_mail = false,
                    _ => {
                        p.peer_mail = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0167 Amendment B (t-6322): the same words, the same rule.
                "mesh.wake_resume" => match crate::mesh_notice::WakeTerminal::parse(unquote(v)) {
                    Some(w) => p.wake_resume = w,
                    None => {
                        p.wake_resume = crate::mesh_notice::WakeTerminal::Off;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0118: anything but `on` or `off` keeps it off (a typo never widens) and is a line not understood.
                "agents.self_report" => match unquote(v) {
                    "on" | "true" => p.self_report = true,
                    "off" | "false" => p.self_report = false,
                    _ => {
                        p.self_report = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0122: anything but `on` or `off` keeps it off (a typo never widens) and is a line not understood.
                "share.items" => match v.trim() {
                    "on" | "true" => p.share.on = true,
                    "off" | "false" => p.share.on = false,
                    _ => {
                        p.share.on = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0122: only `allow` allows; anything else forbids (a typo never widens) and anything but `forbid` is a line not
                // understood.
                "share.mcp_urls" => {
                    p.share.mcp_urls = v.trim() == "allow";
                    if !matches!(v.trim(), "allow" | "forbid") {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                // ADR-0133 decision 4: the HTTPS origins a shared server at a URL may get secret headers for (none unless listed);
                // a value that is not an `https://` origin is a line not understood and adds nothing.
                "share.secret_urls" => {
                    for u in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        match crate::shared_items::https_origin(unquote(u)) {
                            Some(o) => {
                                p.share.secret_urls.insert(o);
                            }
                            None => p.problems.push(line.chars().take(80).collect()),
                        }
                    }
                }
                // ADR-0122 Amendment A: the secrets a shared server may receive here (none unless listed).
                "share.secrets" => {
                    p.share.secrets = v
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "share.mcp_commands" => {
                    p.share.mcp_commands = Some(
                        v.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect(),
                    );
                }
                "files.show_secret" => p.show_secret = v.trim() == "true",
                // ADR-0088 decision 3: an entry not understood adds nothing (a typo never opens a privileged port) and is a line not
                // understood.
                "preview.privileged_ports" | "preview.denied_ports" | "preview.notice_ports" => {
                    if !p.preview_ports.take(k.trim(), unquote(v)) {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                // ADR-0064: a value it does not understand keeps the default (and `workspaces.clean` off) and is a line not understood.
                key if key.starts_with("workspaces.") => {
                    if p.workspaces.take(key, v) != Some(true) {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                // ADR-0089: a value that is not a number keeps the default and is a line the node did not understand.
                "chat.history_max_bytes" => match crate::transcript::Limits::parse_max_bytes(v) {
                    Some(b) => p.history.max_bytes = b,
                    None => p.problems.push(line.chars().take(80).collect()),
                },
                "chat.history_days" => match crate::transcript::Limits::parse_days(v) {
                    Some(d) => p.history.days = d,
                    None => p.problems.push(line.chars().take(80).collect()),
                },
                "signed_commands" => {
                    let pieces: Vec<String> = v
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                    // A piece that is not a command name or pattern (`terminal.input files.write`, `terminal.input; files.write`,
                    // `= terminal.input` from `==`) matches nothing, and the owner meant to gate something: the node cannot read the
                    // line, as one without `=` (agora-ac's F1 on the step after t-3740).
                    if !pieces.iter().all(|piece| signed_pattern(piece)) {
                        p.signed_unread = Some(SignedUnread::Line);
                    }
                    p.signed_commands = crate::grants::SignedCommands(pieces);
                }
                key if key
                    .strip_prefix("device.")
                    .and_then(|s| s.strip_suffix(".projects"))
                    .is_some() =>
                {
                    // A named device with a value that names nothing is a device limited to nothing: a typo never widens.
                    if let Some(id) = key
                        .strip_prefix("device.")
                        .and_then(|s| s.strip_suffix(".projects"))
                        .filter(|id| !id.is_empty())
                    {
                        p.device_projects.insert(
                            id.to_string(),
                            v.split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect(),
                        );
                    }
                }
                "resume" => {
                    p.resume.set = true;
                    p.resume.auto = v.trim() == "auto";
                }
                "resume.kinds" => {
                    p.resume.kinds_set = true;
                    p.resume.kinds = v
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "resume.folders" => p.resume.folders = paths(v),
                "resume.continue" => p.resume.no_carry_on = v.trim() != "on",
                "resume.after_pause" => p.resume.no_after_pause = v.trim() != "on",
                "resume.restore_permissions" => {
                    p.resume.no_restore_permissions = v.trim() != "true"
                }
                "sandbox" => p.sandbox.settings_mut().level = crate::sandbox::Level::parse(v),
                // ADR-0160 Amendment A: on by default (no line). `off` turns it off; any other value (`ON`, a typo) is off too, which
                // never keeps more than the person wrote, and is a line not understood. The last line wins, as for `sandbox`.
                "sandbox.hold" => {
                    let v = v.trim();
                    p.sandbox.settings_mut().hold = v == "on";
                    if v != "on" && v != "off" {
                        p.problems.push(line.chars().take(80).collect());
                    }
                }
                "skip_permissions" => {
                    // `"forbid"` as the ADR writes it means the same as `forbid`.
                    let v = v.trim();
                    let v = v
                        .strip_prefix('"')
                        .and_then(|x| x.strip_suffix('"'))
                        .unwrap_or(v);
                    p.skip_permissions = crate::launch_options::SkipPermissions::parse(v);
                }
                "sandbox.read" => p.sandbox.settings_mut().read = paths(v),
                "sandbox.write" => p.sandbox.settings_mut().write = paths(v),
                "sandbox.sockets" => p.sandbox.settings_mut().sockets = paths(v),
                "sandbox.pass_env" => {
                    p.sandbox.settings_mut().pass_env = crate::sandbox::parse_pass_env(v)
                }
                // ADR-0047 decision 1: a level for one project or one agent kind, which only raises the default for it. A line that
                // names neither well (no id, a kind name with other characters) is a policy problem whose level then holds for every
                // agent: a typo never widens.
                key if key.starts_with("sandbox.project.") || key.starts_with("sandbox.kind.") => {
                    let level = crate::sandbox::Level::parse(unquote(v));
                    let project = key
                        .strip_prefix("sandbox.project.")
                        .filter(|id| !id.is_empty());
                    let kind = key.strip_prefix("sandbox.kind.").filter(|k| {
                        !k.is_empty()
                            && k.chars()
                                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                    });
                    match (project, kind) {
                        (Some(id), _) => p.sandbox.set_project(id, level),
                        (_, Some(kind)) => p.sandbox.set_kind(kind, level),
                        _ => {
                            p.problems.push(key.chars().take(80).collect());
                            malformed_floor = malformed_floor.strictest(level);
                        }
                    }
                }
                key if key.starts_with("credentials.") => {
                    // ADR-0084: a kind with a malformed line is a kind with nothing listed; a typo never widens.
                    let kind = &key["credentials.".len()..];
                    let kind_ok = !kind.is_empty()
                        && kind
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                    match crate::credentials::parse_listed(v) {
                        Some(names) if kind_ok => {
                            p.credentials.insert(kind.to_string(), names);
                            p.credentials_malformed.retain(|k| k != kind);
                        }
                        _ => {
                            p.credentials.remove(kind);
                            if kind_ok {
                                p.credentials_malformed.push(kind.to_string());
                            } else {
                                p.problems.push(key.chars().take(80).collect());
                            }
                        }
                    }
                }
                "agents.install" => match unquote(v) {
                    "on" => p.install_off = false,
                    "off" => p.install_off = true,
                    _ => {
                        p.install_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "agents.self_update" => match unquote(v) {
                    "on" => p.self_update_off = false,
                    "off" => p.self_update_off = true,
                    _ => {
                        p.self_update_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "files.folder_create" => match unquote(v) {
                    "on" => p.folder_create_off = false,
                    "off" => p.folder_create_off = true,
                    _ => {
                        p.folder_create_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "git.clone" => match unquote(v) {
                    "on" => p.git_clone_off = false,
                    "off" => p.git_clone_off = true,
                    _ => {
                        p.git_clone_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0173: anything but `on` or `off` keeps it off (the event names files) and is a line not understood.
                "workspace.held_notice" => match unquote(v) {
                    "on" => p.held_notice = true,
                    "off" => p.held_notice = false,
                    _ => {
                        p.held_notice = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0196 (B): an unknown value opens here (nothing is offered) and is a line not understood.
                "links.open_in" => match unquote(v) {
                    "window" => p.open_in_window = true,
                    "here" => p.open_in_window = false,
                    "auto" => p.open_in_window = !agora_platform::graphical_session(),
                    _ => {
                        p.open_in_window = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "workspace.held_after" => match agora_core::held::parse_threshold(unquote(v)) {
                    Some(ms) => p.held_after_ms = ms,
                    None => p.problems.push(line.chars().take(80).collect()),
                },
                // ADR-0019 Amendment D: anything but `on` or `off` keeps a restart from the window off and is a line not understood.
                "node.restart" => match unquote(v) {
                    "on" => p.restart_off = false,
                    "off" => p.restart_off = true,
                    _ => {
                        p.restart_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // ADR-0067 Amendment A3: anything but `on` or `off` keeps turning a way in on from the window off and is a line not understood.
                "remote.from_window" => match unquote(v) {
                    "on" => p.remote_from_window_off = false,
                    "off" => p.remote_from_window_off = true,
                    _ => {
                        p.remote_from_window_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "github.gh_read" => match unquote(v) {
                    "owner" => p.gh_read_off = false,
                    "off" => p.gh_read_off = true,
                    _ => {
                        p.gh_read_off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "agents.registry" => match unquote(v) {
                    "on" => p.registry.off = false,
                    "off" => p.registry.off = true,
                    _ => {
                        p.registry.off = true;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                // Every deny line adds to the list (a second line never undoes the first), each name quoted or not. A name that is
                // not one of this program's registry kinds is a policy problem: it may be a typo of one the owner meant to switch off.
                "agents.registry.deny" => {
                    for name in v.split(',').map(unquote).filter(|s| !s.is_empty()) {
                        if !crate::manifests::is_registry_kind_name(name) {
                            p.problems.push(
                                format!("agents.registry.deny {name}")
                                    .chars()
                                    .take(80)
                                    .collect(),
                            );
                        }
                        p.registry.deny.insert(name.to_string());
                    }
                }
                "sandbox.trust_manifest" => {
                    p.sandbox.settings_mut().trusted_kinds = v
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                // ADR-0197: a value not understood keeps the default (jobs stay off, a slot, a cap or the budget its default) and is a
                // line not understood: a typo never widens.
                "jobs" => match unquote(v) {
                    "on" => p.jobs.on = true,
                    "off" => p.jobs.on = false,
                    _ => {
                        p.jobs.on = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "jobs.uncapped" => match unquote(v) {
                    "on" => p.jobs.uncapped = true,
                    "off" => p.jobs.uncapped = false,
                    _ => {
                        p.jobs.uncapped = false;
                        p.problems.push(line.chars().take(80).collect());
                    }
                },
                "jobs.build" | "jobs.test" | "jobs.browser" | "jobs.bench" => {
                    match unquote(v)
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n <= MAX_JOB_SLOTS)
                    {
                        Some(n) => {
                            let i = ["jobs.build", "jobs.test", "jobs.browser", "jobs.bench"]
                                .iter()
                                .position(|name| *name == k.trim())
                                .unwrap_or(0);
                            p.jobs.slots[i] = Some(n);
                        }
                        None => p.problems.push(line.chars().take(80).collect()),
                    }
                }
                "jobs.memory.build" | "jobs.memory.test" | "jobs.memory.browser" => {
                    match size(unquote(v)).filter(|n| *n >= MIN_JOB_MEMORY) {
                        Some(n) => {
                            let i = [
                                "jobs.memory.build",
                                "jobs.memory.test",
                                "jobs.memory.browser",
                            ]
                            .iter()
                            .position(|name| *name == k.trim())
                            .unwrap_or(0);
                            p.jobs.memory[i] = Some(n);
                        }
                        None => p.problems.push(line.chars().take(80).collect()),
                    }
                }
                "jobs.target_budget" => match size(unquote(v)).filter(|n| *n >= 1 << 30) {
                    Some(n) => p.jobs.target_budget = Some(n),
                    None => p.problems.push(line.chars().take(80).collect()),
                },
                other => p.problems.push(other.chars().take(80).collect()),
            }
        }
        for _ in before..p.problems.len() {
            p.problem_locs.push((line_no, setting_name(k, v)));
        }
    }
    let all = p.sandbox.settings_mut();
    all.level = all.level.strictest(malformed_floor);
    if !p.problems.is_empty() {
        p.skip_permissions = crate::launch_options::SkipPermissions::Forbid;
    }
    p
}

/// The most slots of one job class a policy may give (a typo of a hundred is not a policy).
const MAX_JOB_SLOTS: u32 = 64;
/// The smallest memory cap a policy may give a job class.
const MIN_JOB_MEMORY: u64 = 64 << 20;

/// ADR-0197 (t-11275): the owner's job runner, from the `jobs` lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobsPolicy {
    /// `jobs = on`: this node runs its agents' jobs. Off by default (the maintainer's word, 2026-12-20).
    pub on: bool,
    /// `jobs.build`, `jobs.test`, `jobs.browser`, `jobs.bench`: how many of each run at once (0 switches the class off); `None`:
    /// the machine's own default.
    pub slots: [Option<u32>; 4],
    /// `jobs.memory.build`, `.test`, `.browser`: each class's memory cap; `None`: the default (a share of the machine).
    pub memory: [Option<u64>; 3],
    /// `jobs.uncapped = on`: a machine that cannot cap a job's memory still runs jobs, uncapped (and says so on each).
    pub uncapped: bool,
    /// `jobs.target_budget`: the most the build and test target folders take together; `None`: 50 GiB.
    pub target_budget: Option<u64>,
}

/// A size as a policy writes it: bytes, or a number with `K`, `M`, `G` or `T` (binary units; a trailing `B` or `iB` is taken too).
/// `None` for anything else, zero, or more than a `u64` holds.
fn size(v: &str) -> Option<u64> {
    let v = v.trim();
    let v = v
        .strip_suffix("iB")
        .or_else(|| v.strip_suffix('B'))
        .unwrap_or(v);
    let (digits, shift) = match v.chars().last()? {
        'K' | 'k' => (&v[..v.len() - 1], 10),
        'M' | 'm' => (&v[..v.len() - 1], 20),
        'G' | 'g' => (&v[..v.len() - 1], 30),
        'T' | 't' => (&v[..v.len() - 1], 40),
        _ => (v, 0),
    };
    let n: u64 = digits.trim().parse().ok().filter(|n| *n > 0)?;
    n.checked_mul(1u64 << shift)
}

/// `sandbox.read` / `sandbox.write`: absolute paths or `~/` below the home folder; a relative or `..` path is dropped, never guessed at.
pub(super) fn paths(v: &str) -> Vec<PathBuf> {
    v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(crate::sandbox::expand)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod jobs_policy_tests {
    use super::*;

    fn policy(text: &str) -> Policy {
        let dir = std::env::temp_dir().join(format!(
            "agora-jobs-policy-{}-{}",
            std::process::id(),
            text.len()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy");
        std::fs::write(&file, text).unwrap();
        let p = read_policy(&file);
        let _ = std::fs::remove_dir_all(&dir);
        p
    }

    /// ADR-0197: jobs are off unless the owner says `jobs = on`; a word it does not know keeps them off and is a line not understood.
    #[test]
    fn jobs_are_off_unless_the_owner_turns_them_on() {
        assert!(!policy("").jobs.on);
        assert!(policy("jobs = on\n").jobs.on);
        let p = policy("jobs = yes\n");
        assert!(!p.jobs.on && !p.problems.is_empty());
        assert!(
            !read_policy(std::path::Path::new("/nonexistent/agora-policy"))
                .jobs
                .on
        );
    }

    /// Slots, caps and the budget are taken when they are what they say; zero, empty, an overflow, a unit typo or a size too small
    /// keep the default and are a line not understood.
    #[test]
    fn job_numbers_are_taken_only_when_they_make_sense() {
        let p = policy("jobs.build = 3\njobs.bench = 0\njobs.memory.test = 12G\njobs.memory.browser = 1536M\njobs.target_budget = 80G\njobs.uncapped = on\n");
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.jobs.slots, [Some(3), None, None, Some(0)]);
        assert_eq!(p.jobs.memory, [None, Some(12 << 30), Some(1536 << 20)]);
        assert_eq!(p.jobs.target_budget, Some(80 << 30));
        assert!(p.jobs.uncapped);
        for bad in [
            "jobs.build = 65",
            "jobs.build = -1",
            "jobs.test = ",
            "jobs.memory.build = 0",
            "jobs.memory.build = ",
            "jobs.memory.build = 99999999999T",
            "jobs.memory.build = 6Q",
            "jobs.memory.build = 1M",
            "jobs.target_budget = 100M",
            "jobs.uncapped = yes",
        ] {
            let p = policy(&format!("{bad}\n"));
            assert_eq!(p.problems.len(), 1, "{bad}");
            assert_eq!(p.jobs, JobsPolicy::default(), "{bad}");
        }
        assert_eq!(size("6GiB"), Some(6 << 30));
        assert_eq!(size("6GB"), Some(6 << 30));
        assert_eq!(size("1024"), Some(1024));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is allowed in tests
mod quota_share_tests {
    use super::read_policy;

    /// ADR-0156 decision 1: `quota.share_to_projects` is off unless the line says `true` or `on`; a typo keeps it off and is a line not
    /// understood, and a missing file keeps it off.
    #[test]
    fn quota_sharing_is_off_unless_the_owner_says_so() {
        let dir = std::env::temp_dir().join(format!("agora-quota-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        assert!(!read_policy(&dir.join("absent")).quota_share_to_projects);
        assert!(read("quota.share_to_projects = true\n").quota_share_to_projects);
        assert!(read("quota.share_to_projects = \"on\"\n").quota_share_to_projects);
        assert!(!read("quota.share_to_projects = off\n").quota_share_to_projects);
        let typo = read("quota.share_to_projects = ture\n");
        assert!(!typo.quota_share_to_projects);
        assert_eq!(typo.problems.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0160 Amendment A (the default-on commit): `sandbox.hold` is on with no line or file (it was off until then: the plan's
    /// real-run proofs and the maintainer's decision turned it on). `off` turns it off; read as `sandbox` is read: trimmed, the last
    /// line wins. Any other value (`ON`, `true`, a typo, quoted) is off, which never keeps more than the person wrote, and is a line not
    /// understood.
    #[test]
    fn confined_agents_are_held_unless_the_policy_says_otherwise() {
        let dir = std::env::temp_dir().join(format!("agora-hold-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let policy = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        let read = |text: &str| policy(text).sandbox.hold();
        assert!(read_policy(&dir.join("absent")).sandbox.hold());
        assert!(read("sandbox = worktree\n"));
        assert!(policy("sandbox = worktree\n").problems.is_empty());
        assert!(read("sandbox.hold = on\n"));
        assert!(read("  sandbox.hold   =   on  \n"));
        assert!(!read("sandbox.hold = off\n"));
        assert!(!read("  sandbox.hold   =   off  \n"));
        assert!(policy("sandbox.hold = off\n").problems.is_empty());
        for other in ["ON", "Off", "true", "yes", "\"on\"", "onn", "of", ""] {
            let p = policy(&format!("sandbox.hold = {other}\n"));
            assert!(!p.sandbox.hold(), "{other:?}");
            assert_eq!(p.problems.len(), 1, "{other:?}");
        }
        // The last line wins, as for `sandbox`.
        assert!(read("sandbox.hold = off\nsandbox.hold = on\n"));
        assert!(!read("sandbox.hold = on\nsandbox.hold = off\n"));
        assert!(!read("sandbox.hold = on\nsandbox.hold = ON\n"));
        let both = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f).sandbox.level_for("p", "k")
        };
        assert_eq!(
            both("sandbox = worktree\nsandbox = off\n"),
            crate::sandbox::Level::Off,
            "the rule sandbox.hold follows"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0156 slice 3 (t-3205 S4b): `task.checkpoint_fetch` is off unless the line says `on` or `true`; a typo keeps it off and is a line
    /// not understood, and a missing file keeps it off.
    #[test]
    fn a_checkpoint_fetch_is_off_unless_the_owner_says_so() {
        let dir = std::env::temp_dir().join(format!("agora-fetch-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        assert!(!read_policy(&dir.join("absent")).checkpoint_fetch);
        assert!(read("task.checkpoint_fetch = on\n").checkpoint_fetch);
        assert!(read("task.checkpoint_fetch = \"true\"\n").checkpoint_fetch);
        assert!(!read("task.checkpoint_fetch = off\n").checkpoint_fetch);
        let typo = read("task.checkpoint_fetch = no\n");
        assert!(!typo.checkpoint_fetch);
        assert_eq!(typo.problems.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0169 decision 6 (t-6003): `flow` is off unless the line says `give` or `give_and_check`; a typo keeps it off and is a line not
    /// understood, and a missing file keeps it off.
    #[test]
    fn a_machine_takes_part_in_no_flow_unless_the_owner_says_so() {
        use super::FlowPolicy;
        let dir = std::env::temp_dir().join(format!("agora-flow-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        assert_eq!(read_policy(&dir.join("absent")).flow, FlowPolicy::Off);
        assert_eq!(read("flow = give\n").flow, FlowPolicy::Give);
        assert_eq!(
            read("flow = \"give_and_check\"\n").flow,
            FlowPolicy::GiveAndCheck
        );
        assert_eq!(read("flow = off\n").flow, FlowPolicy::Off);
        let typo = read("flow = check\n");
        assert_eq!(typo.flow, FlowPolicy::Off);
        assert_eq!(typo.problems.len(), 1);
        assert!(FlowPolicy::Give.gives() && !FlowPolicy::Give.checks());
        assert!(FlowPolicy::GiveAndCheck.gives() && FlowPolicy::GiveAndCheck.checks());
        assert!(!FlowPolicy::Off.gives());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0117 Amendment A: `manifests.updates` is off unless the line says `on` or `true`; a typo keeps it off and is a line not
    /// understood, and a missing file keeps it off.
    #[test]
    fn manifest_updates_are_off_unless_the_owner_says_so() {
        let dir = std::env::temp_dir().join(format!("agora-rules-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            let f = dir.join("policy");
            std::fs::write(&f, text).unwrap();
            read_policy(&f)
        };
        assert!(!read_policy(&dir.join("absent")).manifest_updates);
        assert!(read("manifests.updates = on\n").manifest_updates);
        assert!(read("manifests.updates = \"true\"\n").manifest_updates);
        assert!(!read("manifests.updates = off\n").manifest_updates);
        let typo = read("manifests.updates = yes\n");
        assert!(!typo.manifest_updates);
        assert_eq!(typo.problems.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ADR-0155 slice 2: `team.leader_give`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaderGive {
    Off,
    SameMachine,
    OtherMachines,
}

/// ADR-0169 decision 6: `flow`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FlowPolicy {
    #[default]
    Off,
    Give,
    GiveAndCheck,
}

impl FlowPolicy {
    /// Whether a flow's give may reach this machine's agents.
    pub fn gives(self) -> bool {
        matches!(self, Self::Give | Self::GiveAndCheck)
    }

    /// Whether a flow's check may run here.
    pub fn checks(self) -> bool {
        self == Self::GiveAndCheck
    }

    /// The word `flow.policy_off` names as `policy`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Give => "give",
            Self::GiveAndCheck => "give_and_check",
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is allowed in tests
mod signed_unread_tests {
    use super::{policy_of, read_policy, SignedUnread};
    use crate::grants::SignedCommands;

    fn gates_everything_that_changes_something(signed: &SignedCommands) -> bool {
        SignedCommands::team_default()
            .0
            .iter()
            .all(|c| signed.requires_as(c, false))
    }

    /// The step after t-3740: a policy file the node cannot read may hold a `signed_commands` line, so the node takes the stricter
    /// reading, as it does for every other key it cannot read (threat model T1/T49): every command that changes something needs a grant.
    #[test]
    fn an_unreadable_policy_file_gates_every_command_that_changes_something() {
        let dir = std::env::temp_dir().join(format!("agora-unread-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A folder where the file should be: it exists and cannot be read as text.
        std::fs::create_dir_all(dir.join("policy")).unwrap();
        let p = read_policy(&dir.join("policy"));
        assert_eq!(p.signed_unread, Some(SignedUnread::File));
        assert_eq!(
            p.effective_signed_commands(),
            SignedCommands::team_default()
        );
        // A missing file is the owner's choice of no line, not a file the node could not read.
        let absent = read_policy(&dir.join("absent"));
        assert_eq!(absent.signed_unread, None);
        assert!(absent.effective_signed_commands().0.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `signed_commands` line the parser cannot take (no `=`, or a piece of its value that is not a command name or pattern) may have
    /// meant any set, so the node gates everything that changes something, together with what a readable line names. A typo never
    /// widens. Other lines it does not understand change nothing here.
    #[test]
    fn a_signed_commands_line_the_parser_cannot_take_gates_every_command_that_changes_something() {
        for text in [
            "signed_commands terminal.input\n",
            "signed_commands: files.write\n",
            "  signed_commands\n",
        ] {
            let p = policy_of(text);
            assert_eq!(p.signed_unread, Some(SignedUnread::Line), "{text}");
            assert!(
                gates_everything_that_changes_something(&p.effective_signed_commands()),
                "{text}"
            );
        }
        // A value the parser cannot take (agora-ac's F1): spaces or `;` between commands, or `==`, match nothing, and the owner meant
        // to gate something.
        for text in [
            "signed_commands = terminal.input files.write\n",
            "signed_commands = terminal.input; files.write\n",
            "signed_commands == terminal.input\n",
            "signed_commands = Terminal.Input\n",
            "signed_commands = terminal.input, files.write*x\n",
        ] {
            let p = policy_of(text);
            assert_eq!(p.signed_unread, Some(SignedUnread::Line), "{text}");
            assert!(
                gates_everything_that_changes_something(&p.effective_signed_commands()),
                "{text}"
            );
        }
        // With a readable line beside it: both, nothing dropped.
        let both = policy_of("signed_commands = config.set\nsigned_commands agent.start\n");
        let signed = both.effective_signed_commands();
        assert!(signed.requires_as("config.set", false));
        assert!(gates_everything_that_changes_something(&signed));
        for text in [
            "signed_commands = terminal.input\n",
            "signed_commands = terminal.input, files.write\n",
            "signed_commands = agent.start,terminal.*, ,files.write,\n",
            "signed_commands = *\n",
            "signed_commands = agent.set_mode, worktree-x.y2\n",
            "signed_commands =\n",
            "# signed_commands terminal.input\n",
            "signed_commandsx terminal.input\n",
            "mesh.remote true\n",
        ] {
            assert_eq!(policy_of(text).signed_unread, None, "{text}");
        }
        assert_eq!(
            SignedUnread::File.code(),
            "policy.unreadable",
            "the reason code the node logs"
        );
        assert_eq!(
            SignedUnread::Line.code(),
            "policy.signed_commands_unparseable"
        );
    }
}

#[cfg(test)]
mod restart_policy_tests {
    use super::policy_of;

    /// ADR-0019 Amendment D (t-6297): a restart from the window is on by default; `off` and anything but `on` or `off` switch it off, the
    /// latter as a line not understood (a typo never widens).
    #[test]
    fn a_restart_from_the_window_is_on_by_default_and_a_typo_switches_it_off() {
        assert!(!policy_of("").restart_off);
        assert!(!policy_of("node.restart = on\n").restart_off);
        let off = policy_of("node.restart = off\n");
        assert!(off.restart_off);
        assert!(off.problems.is_empty());
        let typo = policy_of("node.restart = yes\n");
        assert!(typo.restart_off);
        assert_eq!(typo.problems.len(), 1);
    }

    /// ADR-0067 Amendment A3 (t-6760): a way in from the window is allowed by default; `off` and anything but `on` or `off` forbid it,
    /// the latter as a line not understood (a typo never widens).
    #[test]
    fn a_way_in_from_the_window_is_on_by_default_and_a_typo_switches_it_off() {
        assert!(!policy_of("").remote_from_window_off);
        assert!(!policy_of("remote.from_window = on\n").remote_from_window_off);
        let off = policy_of("remote.from_window = off\n");
        assert!(off.remote_from_window_off);
        assert!(off.problems.is_empty());
        let typo = policy_of("remote.from_window = true\n");
        assert!(typo.remote_from_window_off);
        assert_eq!(typo.problems.len(), 1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is allowed in tests
mod resume_default_tests {
    use super::policy_of;

    fn structured() -> Vec<String> {
        vec!["wrongstack-acp".into(), "opencode-acp".into()]
    }

    /// t-13820: a folder the system gave no answer for is neither covered nor not; a listed one stands as it is written; and nothing is
    /// asked of the disk for a kind that is not listed.
    #[test]
    fn a_folder_without_an_answer_is_neither_covered_nor_not() {
        use super::RealFolders;
        let base = agora_platform::canonicalize_plain(&std::env::temp_dir()).unwrap();
        let (dir, there) = (base.join("gone"), base.display().to_string());
        let folder = dir.display().to_string();
        let auto = policy_of(&format!(
            "resume = auto\nresume.kinds = k\nresume.folders = {there}\n"
        ))
        .resume;
        let asked = |kind: &str| auto.real_folders([(kind, folder.as_str())].into_iter(), &[]);
        assert_eq!(auto.covers_in("k", &dir, &[], &asked("k")), Some(true));
        assert!(asked("other").0.is_empty());
        let none = RealFolders::default();
        assert_eq!(auto.covers_in("k", &dir, &[], &none), None);
        assert_eq!(auto.covers_in("other", &dir, &[], &none), Some(false));
        let only = |p: std::path::PathBuf| RealFolders([(dir.clone(), p)].into());
        assert_eq!(
            auto.covers_in("k", &dir, &[], &only(dir.clone())),
            Some(true)
        );
        // Where it really is counts, not its name.
        let away = only(base.parent().unwrap().join("away"));
        assert_eq!(auto.covers_in("k", &dir, &[], &away), Some(false));
    }

    /// ADR-0093 decision 5: with no `resume.kinds` line the structured kinds are covered (where `resume = auto` and the folders say so);
    /// a terminal kind never is, and any `resume.kinds` line, empty included, is exactly the list.
    #[test]
    fn the_structured_kinds_stand_in_for_a_resume_kinds_line_the_owner_did_not_write() {
        // A folder that exists and is absolute on every system, written into the line as the owner would write it (with the system's own
        // separators): `/` is not an absolute path on Windows, so a line naming it names no folder there, and nothing is covered.
        let folder = agora_platform::canonicalize_plain(&std::env::temp_dir()).unwrap();
        let dir = folder.as_path();
        let line = |text: &str| text.replace("FOLDER", &folder.display().to_string());
        let auto = policy_of(&line("resume = auto\nresume.folders = FOLDER\n")).resume;
        assert!(!auto.kinds_set);
        assert!(auto.covers_or_default("wrongstack-acp", dir, &structured()));
        assert!(!auto.covers_or_default("claude-code", dir, &structured()));
        // Without the default list the old rule holds: nothing is listed, nothing is covered.
        assert!(!auto.covers("wrongstack-acp", dir));
        // `resume = ask` brings back nothing, whatever the default.
        let ask = policy_of(&line("resume = ask\nresume.folders = FOLDER\n")).resume;
        assert!(!ask.covers_or_default("wrongstack-acp", dir, &structured()));
        // No folders: still nothing ("both lists must name something").
        let bare = policy_of("resume = auto\n").resume;
        assert!(!bare.covers_or_default("wrongstack-acp", dir, &structured()));
        // The owner's own list replaces the default, so a structured kind left out is left out.
        let own = policy_of(&line(
            "resume = auto\nresume.kinds = claude-code\nresume.folders = FOLDER\n",
        ))
        .resume;
        assert!(own.kinds_set);
        assert!(own.covers_or_default("claude-code", dir, &structured()));
        assert!(!own.covers_or_default("wrongstack-acp", dir, &structured()));
        // An empty `resume.kinds` line means none, not the default.
        let none = policy_of(&line(
            "resume = auto\nresume.kinds =\nresume.folders = FOLDER\n",
        ))
        .resume;
        assert!(none.kinds_set);
        assert!(!none.covers_or_default("wrongstack-acp", dir, &structured()));
    }
}

#[cfg(test)]
mod progress_tests {
    use super::policy_of;
    #[test]
    fn only_explicit_local_agents_get_stop_reminders() {
        for value in ["", "off", "*", "agent-1, all", "other/agent-1"] {
            assert!(policy_of(&format!("mesh.stop_progress = {value}"))
                .stop_progress
                .is_empty());
        }
        assert_eq!(
            policy_of("mesh.stop_progress = agent-1, agent-23")
                .stop_progress
                .len(),
            2
        );
    }
}

#[cfg(test)]
mod resume_policy_tests {
    use super::policy_of;
    use crate::sandbox::Level;

    #[test]
    fn restore_and_continue_are_independent_and_use_the_last_value() {
        let defaults = policy_of("").resume;
        assert!(!defaults.no_restore_permissions);
        assert!(!defaults.no_carry_on);
        for value in ["", "TRUE", "tru", "false"] {
            let p = policy_of(&format!(
                "resume.restore_permissions = true\nresume.restore_permissions = {value}\n\
                resume.continue = on"
            ));
            assert!(p.resume.no_restore_permissions, "{value:?}");
            assert!(!p.resume.no_carry_on);
        }
        let p = policy_of(
            "resume.restore_permissions = false\n\
            resume.restore_permissions =  true\nresume.continue = off",
        );
        assert!(!p.resume.no_restore_permissions);
        assert!(p.resume.no_carry_on);
    }

    #[test]
    fn an_explicitly_empty_kinds_list_is_distinct_from_an_omitted_list() {
        let p = policy_of("resume = auto");
        assert!(p.resume.set && p.resume.auto);
        assert!(!p.resume.kinds_set);
        let p = policy_of("resume = auto\nresume.kinds = fake\nresume.kinds = , ,");
        assert!(p.resume.kinds_set);
        assert!(p.resume.kinds.is_empty());
    }

    #[test]
    fn quoted_duplicate_levels_keep_the_strictest_value_in_each_scope() {
        for (a, b) in [("worktree", "off"), ("off", "worktree")] {
            let p = policy_of(&format!(
                "sandbox = off\nsandbox.kind.fake-2 = \"{a}\"\nsandbox.kind.fake-2 = \"{b}\"\n\
                sandbox.project.demo = \"{b}\"\nsandbox.project.demo = \"{a}\""
            ));
            assert!(p.problems.is_empty(), "{:?}", p.problems);
            assert_eq!(p.sandbox.level_for("demo", "other"), Level::Worktree);
            assert_eq!(p.sandbox.level_for("other", "fake-2"), Level::Worktree);
            assert_eq!(p.sandbox.level_for("other", "other"), Level::Off);
        }
    }

    #[test]
    fn a_malformed_sandbox_line_holds_for_every_agent_whatever_comes_after_it_f517201() {
        for text in [
            "sandbox = off\nsandbox.kind.Codex = worktree\n",
            "sandbox.kind.Codex = worktree\nsandbox = off\n",
            "sandbox.project. = worktree\nsandbox = off\n",
        ] {
            let p = policy_of(text);
            assert!(!p.problems.is_empty(), "{text:?}");
            assert_eq!(
                p.sandbox.level_for("other", "codex"),
                Level::Worktree,
                "{text:?}"
            );
        }
        // The floor never lowers a stricter default, in either order; a later well-formed line never lowers it; two malformed lines
        // keep the stricter.
        for (text, want) in [
            (
                "sandbox = worktree-offline\nsandbox.kind.Codex = worktree\n",
                Level::WorktreeOffline,
            ),
            (
                "sandbox.kind.Codex = worktree\nsandbox = worktree-offline\n",
                Level::WorktreeOffline,
            ),
            (
                "sandbox.kind.Codex = worktree\nsandbox.kind.codex = off\nsandbox = off\n",
                Level::Worktree,
            ),
            (
                "sandbox.kind.A = worktree\nsandbox.kind.B = worktree-offline\nsandbox = off\n",
                Level::WorktreeOffline,
            ),
        ] {
            assert_eq!(
                policy_of(text).sandbox.level_for("other", "codex"),
                want,
                "{text:?}"
            );
        }
    }

    #[test]
    fn problem_locs_record_line_numbers_and_keys_never_values() {
        let p = policy_of(
            "# comment\n\nbogus_key = secret-val\nsigned_commands\nresume.continue = maybe\n",
        );
        assert_eq!(p.problem_locs.len(), 2, "{:?}", p.problem_locs);
        assert_eq!(p.problem_locs[0], (3, Some("bogus_key".into())));
        assert_eq!(p.problem_locs[1], (4, None));
        assert!(
            p.problem_locs
                .iter()
                .all(|(_, k)| k.as_deref().is_none_or(|s| !s.contains("secret-val"))),
            "value leaked into problem_locs"
        );
        // t-19230: no digit in the name, and something must stand after `=`.
        let p2 = policy_of("ghp_abc123=\ntoken abc==\nbogus_setting = bad\n");
        let locs2: Vec<_> = p2
            .problem_locs
            .iter()
            .map(|(n, k)| (*n, k.as_deref()))
            .collect();
        assert_eq!(
            locs2,
            vec![(1, None), (2, None), (3, Some("bogus_setting"))]
        );
        // A secret that ends in `=` stands before the sign: its line has a number only.
        let p = policy_of("token abc==\nQWxhZGRpbg==\nsandbox.cladue = on = off\n");
        let locs: Vec<_> = p
            .problem_locs
            .iter()
            .map(|(n, k)| (*n, k.as_deref()))
            .collect();
        assert_eq!(locs, [(1, None), (2, None), (3, Some("sandbox.cladue"))]);
    }
}
