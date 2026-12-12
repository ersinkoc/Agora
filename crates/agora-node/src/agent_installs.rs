//! ADR-0142 (ADR-0087 rung 4): installing an agent program on this machine from the window. The node answers three commands from its
//! own signed list: the owner's (`<AGORA_HOME>/agent-list.json`, which only `agora agent source add` on the machine writes), or else
//! the first-party list a release or the hub brought, kept only once it opened under this machine's release key (ADR-0142 Amendment
//! B, `inst::keep_first_party`):
//!
//! - `AgentPackageList`: what the list offers here and what is installed, with no network and no signature;
//! - `AgentInstallPlan`: the exact action installing one of them would take, and the hash a person signs;
//! - `AgentInstall`: the install itself, on a person's signed word (verified where the hub's command entered,
//!   `grants::agent_install_action`; the local socket is the owner). The plan is made again under the machine's install lock and must
//!   hash to exactly what was signed; it answers at once and runs on a thread of its own, one at a time, ending with
//!   `AgentInstallFinished`.
//!
//! The hub never chooses what is offered or what is installed: every field comes from the node's own list and state.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use agora_adapters::agent_install::{self as inst, Approval, Change, Code, InstallError};
use agora_protocol::v1::{self, event::Body, AgentPackageState};
use agora_protocol::{Error, ErrorCode};

/// The capability a node offers while it can install from its list (ADR-0142 item 1).
pub const CAPABILITY: &str = "agents.install";

/// Whether this machine offers installs now: its policy allows them and it keeps a list (the owner's, or the first-party one). Read
/// again at each dial.
pub fn offered(home: &Path, install_off: bool) -> bool {
    !install_off && inst::has_list(home)
}

/// The release key this machine pins (`<AGORA_HOME>/release-key`, else the one the program carries): what the first-party list is
/// checked under, the same pin as its updates. `None` when that file is there but is not one key (never another key in its place).
pub fn release_key(home: &Path) -> Option<agora_protocol::sshsig::PublicKey> {
    crate::release::pinned_key(&home.join("release-key")).ok()
}

/// The list this machine offers from at `now_ms` ([`inst::load_offered`]).
fn offered_list(
    home: &Path,
    now_ms: u64,
) -> Result<agora_adapters::agent_packages::AgentList, InstallError> {
    inst::load_offered(home, release_key(home).as_ref(), now_ms)
}

/// [`offered`] for the node whose data folder is `data` (its policy file there), with `<AGORA_HOME>` from the environment, as the
/// node's own installs use. `None` (a link without a data folder, tests): not offered.
pub fn offered_for(data: Option<&Path>) -> bool {
    data.is_some_and(|d| {
        offered(
            &agora_adapters::package::agora_home(),
            crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).install_off,
        )
    })
}

/// The installs of one node.
pub struct Installs {
    /// `<AGORA_HOME>`: the list, the root key, and `agents/` live here.
    home: PathBuf,
    node_id: String,
    /// `agents.install = off` (or a typo, or an unreadable policy): every `AgentInstall` is refused; the list and plans stay readable.
    /// Used only without a policy file ([`Self::with_policy_file`]), as in tests.
    off: bool,
    /// The node's policy file, read again at each install so the local socket and the hub's path (whose capability is offered at each
    /// dial from the same file) always agree.
    policy: Option<PathBuf>,
    /// Set while an install runs (one at a time; the install lock also holds across processes).
    busy: Arc<AtomicBool>,
    attempts: AtomicU64,
    /// Where `AgentInstallFinished` is recorded. `None` (tests): not recorded.
    events: Option<Arc<crate::daemon::EventSink>>,
}

impl Installs {
    pub fn new(
        home: PathBuf,
        node_id: String,
        off: bool,
        events: Option<Arc<crate::daemon::EventSink>>,
    ) -> Self {
        Self {
            home,
            node_id,
            off,
            policy: None,
            busy: Arc::new(AtomicBool::new(false)),
            attempts: AtomicU64::new(0),
            events,
        }
    }

    /// Reads `agents.install` from the node's policy file at each install instead of once.
    #[must_use]
    pub fn with_policy_file(mut self, path: PathBuf) -> Self {
        self.policy = Some(path);
        self
    }

    /// ADR-0166: the one slot an install holds while it runs, shared with the self-updates so they never overlap with an install.
    pub fn busy_slot(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.busy)
    }

    fn is_off(&self) -> bool {
        self.policy
            .as_deref()
            .map_or(self.off, |p| crate::daemon::read_policy(p).install_off)
    }

    fn list(&self) -> Result<agora_adapters::agent_packages::AgentList, Error> {
        offered_list(&self.home, crate::daemon::now_ms()).map_err(|e| wire("", &e))
    }

    /// `AgentPackageList`: every name the list has, with its state here. ADR-0142 Amendment C: a tree entry is offered only to a window
    /// that can show its files (`tree`), else not offered here; an entry of a kind this node does not know (a format-2 list's) is
    /// listed as not offered here.
    pub fn packages(&self, tree: bool) -> Result<v1::AgentPackageListResult, Error> {
        let list = self.list()?;
        let platform = agora_platform::platform_key();
        let platform = platform.as_deref();
        let packages: Vec<v1::AgentPackage> = list
            .names()
            .into_iter()
            .filter_map(|name| {
                let entry = list.entries().iter().find(|a| a.name == name)?;
                let installed = inst::installed_version(&self.home, name);
                let program = entry.provides.first().map(String::as_str).unwrap_or(name);
                let state = match platform.map(|p| inst::plan(&list, name, p, &self.home)) {
                    None | Some(Err(_)) => AgentPackageState::NotOfferedHere,
                    Some(Ok(p)) if p.tree.is_some() && !tree => AgentPackageState::NotOfferedHere,
                    Some(Ok(p)) => match p.change {
                        Change::Fresh => AgentPackageState::Missing,
                        Change::Same => AgentPackageState::Installed,
                        Change::Upgrade => AgentPackageState::Outdated,
                        Change::Downgrade => AgentPackageState::NewerThanAllowed,
                    },
                };
                let state = if crate::doctor::install_unsafe(&self.home, program) {
                    AgentPackageState::Broken
                } else {
                    state
                };
                let yours = installed.is_none()
                    && matches!(
                        crate::doctor::locate_in(&self.home, program),
                        Some(crate::doctor::Found::You(_))
                    );
                Some(v1::AgentPackage {
                    name: entry.name.clone(),
                    display: entry.display.clone(),
                    publisher: entry.publisher.clone(),
                    version: entry.version.clone(),
                    installed_version: installed.unwrap_or_default(),
                    state: state.into(),
                    installed_by_you: yours,
                    changelog: entry.changelog.clone(),
                    // Not while the live install is unsafe to use: going back is offered from a sound state only.
                    kept_versions: platform
                        .filter(|_| state != AgentPackageState::Broken)
                        .map(|p| inst::kept_versions(&list, name, p, &self.home))
                        .unwrap_or_default(),
                })
            })
            .collect();
        let mut packages = packages;
        packages.extend(list.skipped().iter().map(|(name, _)| v1::AgentPackage {
            name: name.clone(),
            state: AgentPackageState::NotOfferedHere.into(),
            ..Default::default()
        }));
        Ok(v1::AgentPackageListResult {
            list_version: list.version,
            packages,
        })
    }

    /// The node's plan for `name` at `version` (empty: the list's; another one only a version this machine keeps, ADR-0142 Amendment A).
    fn plan(
        &self,
        list: &agora_adapters::agent_packages::AgentList,
        name: &str,
        version: &str,
    ) -> Result<inst::Plan, InstallError> {
        if !agora_adapters::package::valid_name(name) {
            return Err(InstallError {
                code: Code::NotOffered,
                detail: "unknown_name".into(),
            });
        }
        inst::plan_version(list, name, version, &this_platform()?, &self.home)
    }

    /// `AgentInstallPlan`: the exact action and its hash.
    pub fn plan_result(
        &self,
        req: &v1::AgentInstallPlan,
    ) -> Result<v1::AgentInstallPlanResult, Error> {
        let list = self.list()?;
        let plan = self
            .plan(&list, &req.name, &req.version)
            .map_err(|e| wire(&req.name, &e))?;
        // ADR-0142 Amendment C decision 4: a tree's plan goes only to a window that shows its files before it is signed.
        if plan.tree.is_some() && !req.tree {
            return Err(wire(
                &req.name,
                &InstallError {
                    code: Code::NotOffered,
                    detail: "window".into(),
                },
            ));
        }
        let action = inst::action(&plan, &self.node_id, list.version);
        if !agora_protocol::agent_install::tree_fields_agree(&action) {
            return Err(wire(
                &req.name,
                &InstallError {
                    code: Code::IndexInvalid,
                    detail: "tree_fields".into(),
                },
            ));
        }
        Ok(v1::AgentInstallPlanResult {
            action_hash: inst::action_hash(&plan, &self.node_id, list.version).to_vec(),
            action: Some(Box::new(action)),
        })
    }

    /// `AgentInstall`, its signature already verified. Refused at once when the policy is off, another install runs, or the plan now
    /// is not what was signed; otherwise answered with the attempt's id and run on a thread, which plans again under the install lock.
    pub fn start(&self, req: &v1::AgentInstall) -> Result<v1::AgentInstallStarted, Error> {
        self.start_with(req, move |home, replan| {
            let (resolver, fetcher, signatures) = inst::strict_tools();
            let tools = inst::Tools::new(&resolver, &fetcher, &signatures);
            inst::install_replanned(home, &tools, replan)
        })
    }

    pub(crate) fn start_with(
        &self,
        req: &v1::AgentInstall,
        install: impl FnOnce(
                &Path,
                &dyn Fn() -> Result<(inst::Plan, Approval), InstallError>,
            ) -> Result<inst::Outcome, InstallError>
            + Send
            + 'static,
    ) -> Result<v1::AgentInstallStarted, Error> {
        if self.is_off() {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", self.node_id.as_str())
                .with("rule", "install_off"));
        }
        // What a person signed must be what this node would do now (checked again under the lock on the thread).
        let list = self.list()?;
        let plan = self
            .plan(&list, &req.name, &req.version)
            .map_err(|e| wire(&req.name, &e))?;
        // ADR-0142 item 6: going back only when the request named the version itself (the window's "Go back to X").
        Approval::signed(
            &plan,
            &self.node_id,
            list.version,
            &req.action_hash,
            !req.version.is_empty(),
        )
        .map_err(|e| wire(&req.name, &e))?;
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(wire(
                &req.name,
                &InstallError {
                    code: Code::InProgress,
                    detail: "node".into(),
                },
            ));
        }
        let install_id = format!(
            "install-{}-{}",
            crate::daemon::now_ms(),
            self.attempts.fetch_add(1, Ordering::Relaxed)
        );
        let (home, node_id, busy, events) = (
            self.home.clone(),
            self.node_id.clone(),
            Arc::clone(&self.busy),
            self.events.clone(),
        );
        let (name, version, hash, id) = (
            req.name.clone(),
            req.version.clone(),
            req.action_hash.clone(),
            install_id.clone(),
        );
        let previous = plan.installed.clone().unwrap_or_default();
        let planned_version = plan.version.clone();
        let spawned = std::thread::Builder::new()
            .name("agora-agent-install".into())
            .spawn(move || {
                // The slot is let go however the thread ends, a panic included, so one failed install never blocks the next.
                let _release = Release(busy);
                // Planned again from the list as it is now, under the install lock: the list, the installed version and any other
                // install are what the person signed, or nothing is done.
                let replan = || -> Result<(inst::Plan, Approval), InstallError> {
                    let list = offered_list(&home, crate::daemon::now_ms())?;
                    if !agora_adapters::package::valid_name(&name) {
                        return Err(InstallError {
                            code: Code::NotOffered,
                            detail: "unknown_name".into(),
                        });
                    }
                    // A kept version's program is read again here: a folder changed since the plan is `approval_mismatch`.
                    let plan =
                        inst::plan_version(&list, &name, &version, &this_platform()?, &home)?;
                    let approval = Approval::signed(
                        &plan,
                        &node_id,
                        list.version,
                        &hash,
                        !version.is_empty(),
                    )?;
                    Ok((plan, approval))
                };
                let outcome = install(&home, &replan);
                let finished = match &outcome {
                    Ok(o) => v1::AgentInstallFinished {
                        install_id: id,
                        name: name.clone(),
                        version: o.version.clone(),
                        previous_version: o.previous.clone().unwrap_or_default(),
                        error_code: String::new(),
                        detail: String::new(),
                    },
                    Err(e) => v1::AgentInstallFinished {
                        install_id: id,
                        name: name.clone(),
                        version: planned_version,
                        previous_version: previous,
                        error_code: wire_code_of(e).as_str().to_string(),
                        detail: detail_word(e),
                    },
                };
                if let Some(events) = events {
                    events.record_bodies(vec![Body::AgentInstallFinished(finished)]);
                }
            });
        if spawned.is_err() {
            self.busy.store(false, Ordering::Release);
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "agent_install_thread"));
        }
        Ok(v1::AgentInstallStarted { install_id })
    }
}

/// Lets go of the node's one install slot when dropped.
struct Release(Arc<AtomicBool>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The wire code of an install result. The rung-3 codes that have no `agent.install.*` code of their own on the wire (ADR-0142
/// item 8 lists sixteen) are carried by the nearest one, their detail word saying which: a launcher name another agent owns is
/// `not_offered` (`conflict`), a missing `curl` or `ssh-keygen` is `unsupported_platform` (`tool_missing`), a file system failure the
/// system refused for want of rights is `needs_admin` (ADR-0087 item 7), and any other file system failure is `internal` with the I/O
/// error's kind (gmktec's review of t-616: "needs admin" would send the person after rights that are not the problem).
pub fn wire_code_of(e: &InstallError) -> ErrorCode {
    if e.code == Code::IoFailed && e.detail != "permissiondenied" {
        return ErrorCode::Internal;
    }
    wire_code(e.code)
}

/// [`wire_code_of`] by the code alone (an I/O failure counted as refused rights).
pub fn wire_code(c: Code) -> ErrorCode {
    match c {
        Code::IndexInvalid => ErrorCode::AgentInstallIndexInvalid,
        Code::NotApproved => ErrorCode::AgentInstallNotApproved,
        Code::ApprovalMismatch => ErrorCode::AgentInstallApprovalMismatch,
        Code::DownloadFailed => ErrorCode::AgentInstallDownloadFailed,
        Code::ChecksumMismatch => ErrorCode::AgentInstallChecksumMismatch,
        Code::SignatureInvalid => ErrorCode::AgentInstallSignatureInvalid,
        Code::DiskFull => ErrorCode::AgentInstallDiskFull,
        Code::VerifyFailed => ErrorCode::AgentInstallVerifyFailed,
        Code::Timeout => ErrorCode::AgentInstallTimeout,
        Code::UnsupportedPlatform | Code::ToolMissing => ErrorCode::AgentInstallUnsupportedPlatform,
        Code::InProgress => ErrorCode::AgentInstallInProgress,
        Code::Revoked => ErrorCode::AgentInstallRevoked,
        Code::Downgrade => ErrorCode::AgentInstallDowngrade,
        Code::UnsupportedFormat => ErrorCode::AgentInstallUnsupportedFormat,
        Code::NotOffered | Code::Conflict => ErrorCode::AgentInstallNotOffered,
        Code::IoFailed => ErrorCode::AgentInstallNeedsAdmin,
    }
}

/// The detail word on the wire: the install's own, or for a code carried by another one, the rung-3 code's last word first.
fn detail_word(e: &InstallError) -> String {
    let word = match e.code {
        Code::ToolMissing => format!("tool_missing_{}", e.detail),
        Code::Conflict => format!("conflict_{}", e.detail),
        _ => e.detail.clone(),
    };
    word.chars().take(64).collect()
}

fn wire(name: &str, e: &InstallError) -> Error {
    let name: String = name.chars().take(64).collect();
    match wire_code_of(e) {
        ErrorCode::Internal => Error::new(ErrorCode::Internal).with(
            "incident_id",
            format!("agent_install_{}", detail_word(e)).as_str(),
        ),
        code => Error::new(code)
            .with("name", name.as_str())
            .with("detail", detail_word(e).as_str()),
    }
}

/// This machine's platform key, or `unsupported_platform` where Agora names none.
fn this_platform() -> Result<String, InstallError> {
    agora_platform::platform_key().ok_or(InstallError {
        code: Code::UnsupportedPlatform,
        detail: "this_system".into(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// A home holding a list signed by a fake root key, offering `fake-agent` `version` for this machine.
    struct Home(PathBuf);
    impl Home {
        fn with_list(tag: &str, version: &str) -> Self {
            Self::with_policy(tag, version, json!({"version_policy": "track"}))
        }

        /// [`Self::with_list`] with the entry's policy fields (`version_policy`, `min`, `max`) as given.
        fn with_policy(tag: &str, version: &str, policy: serde_json::Value) -> Self {
            let home =
                std::env::temp_dir().join(format!("agora-installs-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(&home).unwrap();
            let root = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
            let publisher = Ed25519KeyPair::from_seed_unchecked(&[2; 32]).unwrap();
            let platform = agora_platform::platform_key().unwrap();
            let mut payload = json!({
                "version": 3, "expires_ms": 4_000_000_000_000_u64,
                "publishers": [{"id": "fake-official", "key": hex(publisher.public_key().as_ref()), "revoked": false}],
                "agents": [{
                    "name": "fake-agent", "display": "Fake Agent",
                    "changelog": "https://agents.example.com/changes", "homepage": "https://agents.example.com",
                    "publisher": "fake-official", "version_policy": "track", "version": version,
                    "provides": ["fake-agent"],
                    "verify": {"args": ["--version"], "regex": "fake-agent [0-9]+"},
                    "installer": {"kind": "binary-download", "platforms": {platform: {
                        "url": "https://agents.example.com/fake-agent", "sha256": "00".repeat(32)
                    }}},
                }],
            });
            for (k, v) in policy.as_object().unwrap() {
                // ADR-0142 Amendment C: `format` and `agents_more` shape the list itself, the rest the entry.
                match k.as_str() {
                    "format" => payload["format"] = v.clone(),
                    "agents_more" => {
                        for more in v.as_array().unwrap() {
                            payload["agents"].as_array_mut().unwrap().push(more.clone());
                        }
                    }
                    _ => payload["agents"][0][k] = v.clone(),
                }
            }
            let payload = payload.to_string();
            let envelope =
                json!({"payload": payload, "sig": hex(root.sign(payload.as_bytes()).as_ref())})
                    .to_string();
            std::fs::write(inst::source_path(&home), envelope).unwrap();
            std::fs::write(inst::root_key_path(&home), hex(root.public_key().as_ref())).unwrap();
            Self(home)
        }
        /// Writes a list offering `version` into an existing home (the returned value must not remove it: it is forgotten).
        fn with_list_at(home: &Path, version: &str) -> Self {
            let fresh = Self::with_list("rewrite", version);
            std::fs::copy(inst::source_path(&fresh.0), inst::source_path(home)).unwrap();
            Self(fresh.0.clone())
        }

        fn installs(&self, off: bool) -> Installs {
            Installs::new(self.0.clone(), "node-a".into(), off, None)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// ADR-0142 Amendment C decision 4: a tree entry (in a format-2 list) is listed and planned only for a window that shows its files
    /// (`tree`); an entry of a kind this node does not know is listed as not offered here; the tree's plan carries every file.
    #[test]
    fn a_tree_is_offered_only_to_a_window_that_shows_its_files() {
        let platform = agora_platform::platform_key().unwrap();
        // The entrypoint is named as this system names a program (`.exe` on Windows), as a real list's entry for it is.
        let main = format!("bin/fake-agent{}", agora_platform::EXECUTABLE_SUFFIX);
        let home = Home::with_policy(
            "tree-window",
            "1.0.0",
            json!({
                "format": 2,
                "installer": {"kind": "archive-tree", "platforms": {platform: {
                    "url": "https://agents.example.com/fake-agent.tar.gz", "sha256": "00".repeat(32),
                    "root": "pkg", "entrypoint": main,
                    "files": [{"path": main, "exec": true}, {"path": "lib/data"}]}}},
                "agents_more": [{
                    "name": "later-agent", "display": "Later", "publisher": "fake-official",
                    "changelog": "https://agents.example.com/changes", "homepage": "https://agents.example.com",
                    "version_policy": "track", "version": "1.0.0", "provides": ["later"],
                    "verify": {"args": ["--version"], "regex": "later"},
                    "installer": {"kind": "flatpak", "ref": "org.example.Later"}}],
            }),
        );
        let i = home.installs(false);
        let state = |tree: bool, name: &str| {
            i.packages(tree)
                .unwrap()
                .packages
                .into_iter()
                .find(|p| p.name == name)
                .map(|p| p.state())
        };
        assert_eq!(
            state(false, "fake-agent"),
            Some(AgentPackageState::NotOfferedHere)
        );
        assert_eq!(state(true, "fake-agent"), Some(AgentPackageState::Missing));
        assert_eq!(
            state(true, "later-agent"),
            Some(AgentPackageState::NotOfferedHere)
        );
        let plan = |tree: bool| {
            i.plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                tree,
                ..Default::default()
            })
        };
        let refused = plan(false).unwrap_err();
        assert_eq!(
            (refused.code, refused.params.get("detail")),
            (
                ErrorCode::AgentInstallNotOffered,
                Some(&agora_protocol::ParamValue::from("window"))
            )
        );
        let action = plan(true).unwrap().action.unwrap();
        assert_eq!(
            (
                action.installer.as_str(),
                action.archive_root.as_str(),
                action.files.len()
            ),
            ("archive-tree", "pkg", 2)
        );
    }

    fn signed(i: &Installs, version: &str) -> v1::AgentInstall {
        let plan = i
            .plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: version.into(),
                tree: false,
            })
            .unwrap();
        v1::AgentInstall {
            name: "fake-agent".into(),
            version: version.into(),
            action_hash: plan.action_hash,
            authorization: None,
        }
    }

    /// Waits for the install thread to let go of the node's one install slot.
    fn settled(i: &Installs) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while i.busy.load(Ordering::Acquire) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!i.busy.load(Ordering::Acquire));
    }

    #[test]
    fn without_a_list_nothing_is_offered() {
        let home = std::env::temp_dir().join(format!("agora-installs-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert!(!offered(&home, false));
        let i = Installs::new(home.clone(), "node-a".into(), false, None);
        let e = i.packages(false).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentInstallIndexInvalid);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// ADR-0142 Amendment B: a machine with only the first-party list (kept under the release key it pins) offers from it, the plan
    /// included; the owner's own list, once added, comes first; a list signature never passes for a release manifest's, nor the other
    /// way round.
    #[test]
    fn the_first_party_list_is_offered_under_the_pinned_release_key() {
        use crate::release::tests::Key;
        use agora_protocol::release::AGENT_LIST_NAMESPACE;
        let owner = Home::with_list("first-party", "1.2.3");
        let home = owner.0.clone();
        let envelope: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(inst::source_path(&home)).unwrap())
                .unwrap();
        let payload = envelope["payload"].as_str().unwrap().to_string();
        std::fs::remove_file(inst::source_path(&home)).unwrap();
        assert!(!offered(&home, false));
        let release = Key::new();
        std::fs::write(home.join("release-key"), release.public_text()).unwrap();
        let sig = release.sign(AGENT_LIST_NAMESPACE, payload.as_bytes());
        // The program's own key would not open it: this test's key is pinned in <AGORA_HOME>/release-key.
        let pinned = release_key(&home).unwrap();
        inst::keep_first_party(&home, &payload, &sig, &pinned, 1).unwrap();
        assert!(offered(&home, false));
        assert!(!offered(&home, true));
        let i = Installs::new(home.clone(), "node-a".into(), false, None);
        let list = i.packages(false).unwrap();
        assert_eq!((list.list_version, list.packages.len()), (3, 1));
        let plan = i
            .plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: String::new(),
                tree: false,
            })
            .unwrap();
        assert_eq!(plan.action.unwrap().list_version, 3);
        // Under another pin it no longer opens: nothing is offered from it (fail closed).
        std::fs::write(home.join("release-key"), Key::new().public_text()).unwrap();
        assert_eq!(
            i.packages(false).unwrap_err().code,
            ErrorCode::AgentInstallIndexInvalid
        );
        // A pin file that is not a key: refused, never the built-in key in its place.
        std::fs::write(home.join("release-key"), "not a key").unwrap();
        assert!(release_key(&home).is_none());
        assert_eq!(
            i.packages(false).unwrap_err().code,
            ErrorCode::AgentInstallIndexInvalid
        );
        // Namespaces both ways: the list's signature is no manifest's, and a manifest's no list's.
        let manifest = crate::release::tests::manifest("0.3.53", "stable", b"x");
        let as_list = release.sign(AGENT_LIST_NAMESPACE, manifest.as_bytes());
        assert!(
            crate::release::verify_manifest(manifest.as_bytes(), &as_list, &release.public())
                .is_err()
        );
        let as_manifest = release.sign(crate::release::MANIFEST_NAMESPACE, payload.as_bytes());
        assert!(agora_adapters::agent_packages::verify_first_party_list(
            &payload,
            &as_manifest,
            &release.public(),
            1,
            0
        )
        .is_err());
    }

    #[test]
    fn doctor_says_how_long_the_first_party_list_lasts_and_writes_nothing() {
        use crate::doctor::{agent_list_checks, Status};
        use crate::release::tests::Key;
        use agora_protocol::release::AGENT_LIST_NAMESPACE;
        const DAY: u64 = 24 * 60 * 60 * 1000;
        const EXPIRES: u64 = 4_000_000_000_000;
        let owner = Home::with_list("doctor-list", "1.2.3");
        let home = owner.0.clone();
        let of = |now: u64| {
            agent_list_checks(&home, now)
                .into_iter()
                .map(|c| (c.id, c.status, c.detail))
                .collect::<Vec<_>>()
        };
        // The owner's own list is the source: the first-party one is not reported.
        assert!(of(1).is_empty());
        let envelope: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(inst::source_path(&home)).unwrap())
                .unwrap();
        let payload = envelope["payload"].as_str().unwrap().to_string();
        std::fs::remove_file(inst::source_path(&home)).unwrap();
        // No list kept at all: nothing to say.
        assert!(of(1).is_empty());
        let release = Key::new();
        std::fs::write(home.join("release-key"), release.public_text()).unwrap();
        let sig = release.sign(AGENT_LIST_NAMESPACE, payload.as_bytes());
        inst::keep_first_party(&home, &payload, &sig, &release_key(&home).unwrap(), 1).unwrap();
        let state = inst::first_party_state_path(&home);
        let record = std::fs::read(&state).unwrap();
        assert_eq!(
            of(EXPIRES - 100 * DAY),
            [("agent-list", Status::Ok, "100".to_string())]
        );
        assert_eq!(
            of(EXPIRES - 30 * DAY),
            [("agent-list", Status::Ok, "30".to_string())]
        );
        assert_eq!(
            of(EXPIRES - 30 * DAY + 1),
            [("agent-list-expiring", Status::Warn, "29".to_string())]
        );
        assert_eq!(
            of(EXPIRES + 1),
            [("agent-list-expired", Status::Warn, String::new())]
        );
        // Another pin: the kept list does not open, and doctor says why.
        std::fs::write(home.join("release-key"), Key::new().public_text()).unwrap();
        assert_eq!(
            of(1),
            [("agent-list-refused", Status::Warn, "signature".to_string())]
        );
        std::fs::write(home.join("release-key"), "not a key").unwrap();
        assert_eq!(
            of(1),
            [(
                "agent-list-refused",
                Status::Warn,
                "release_key".to_string()
            )]
        );
        // Read only: the record is as the keep left it.
        assert_eq!(std::fs::read(&state).unwrap(), record);
        // A record ahead of the kept list: doctor names the record, so the owner can start again.
        std::fs::write(home.join("release-key"), release.public_text()).unwrap();
        std::fs::write(&state, "{\"version\":99}\n").unwrap();
        let checks = agent_list_checks(&home, 1);
        assert_eq!(
            (checks[0].id, checks[0].detail.as_str()),
            ("agent-list-record", "rollback")
        );
        assert_eq!(checks[0].args, [("path", state.display().to_string())]);
    }

    #[test]
    fn the_list_says_what_is_offered_and_the_plan_is_the_nodes_own() {
        let home = Home::with_list("list", "1.2.3");
        assert!(offered(&home.0, false));
        assert!(
            !offered(&home.0, true),
            "agents.install = off offers nothing"
        );
        let i = home.installs(false);
        let list = i.packages(false).unwrap();
        assert_eq!(list.list_version, 3);
        assert_eq!(list.packages.len(), 1);
        let p = &list.packages[0];
        assert_eq!(
            (p.name.as_str(), p.display.as_str(), p.version.as_str()),
            ("fake-agent", "Fake Agent", "1.2.3")
        );
        assert_eq!(p.state(), AgentPackageState::Missing);
        assert!(p.installed_version.is_empty());
        let plan = i
            .plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: String::new(),
                tree: false,
            })
            .unwrap();
        let action = plan.action.unwrap();
        assert_eq!(
            (action.node_id.as_str(), action.list_version),
            ("node-a", 3)
        );
        assert_eq!(
            plan.action_hash,
            agora_protocol::agent_install::action_bytes(&action).pipe_sha256()
        );
        // Another version (going back) and an unknown name are not offered.
        for (name, version) in [("fake-agent", "1.0.0"), ("other", ""), ("../x", "")] {
            let e = i
                .plan_result(&v1::AgentInstallPlan {
                    name: name.into(),
                    version: version.into(),
                    tree: false,
                })
                .unwrap_err();
            assert_eq!(
                e.code,
                ErrorCode::AgentInstallNotOffered,
                "{name} {version}"
            );
        }
    }

    trait Sha {
        fn pipe_sha256(self) -> Vec<u8>;
    }
    impl Sha for Vec<u8> {
        fn pipe_sha256(self) -> Vec<u8> {
            ring::digest::digest(&ring::digest::SHA256, &self)
                .as_ref()
                .to_vec()
        }
    }

    #[test]
    fn an_install_runs_once_at_a_time_and_only_what_was_signed() {
        let home = Home::with_list("start", "1.2.3");
        let i = home.installs(false);
        let good = signed(&i, "1.2.3");
        // One byte off: refused at once, nothing started.
        let mut off = good.clone();
        off.action_hash[0] ^= 1;
        let e = i.start_with(&off, |_, _| unreachable!()).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentInstallApprovalMismatch);
        assert!(!i.busy.load(Ordering::Acquire));
        // The signed one starts; a second meanwhile is `in_progress`.
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let started = i
            .start_with(&good, move |_, replan| {
                let checked = replan().map(|(p, _)| p.version);
                seen_tx.send(checked).unwrap();
                let _ = go_rx.recv();
                Err(InstallError {
                    code: Code::DownloadFailed,
                    detail: "test".into(),
                })
            })
            .unwrap();
        assert!(started.install_id.starts_with("install-"));
        // On the thread, the plan made again still matches what was signed.
        assert_eq!(seen_rx.recv().unwrap().unwrap(), "1.2.3");
        let busy = i.start_with(&good, |_, _| unreachable!()).unwrap_err();
        assert_eq!(busy.code, ErrorCode::AgentInstallInProgress);
        go_tx.send(()).unwrap();
        settled(&i);
    }

    #[test]
    fn the_plan_is_checked_again_on_the_thread() {
        let home = Home::with_list("replan", "1.2.3");
        let i = home.installs(false);
        // Signed for "the list's version" (empty): what is checked is the hash of the node's plan, not the version asked for.
        let good = signed(&i, "");
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let path = home.0.clone();
        i.start_with(&good, move |_, replan| {
            // The list changed after the window showed the plan: the signature no longer holds.
            drop(Home::with_list_at(&path, "1.2.4"));
            let r = replan().map(|_| ()).map_err(|e| e.code);
            seen_tx.send(r).unwrap();
            Err(InstallError {
                code: Code::ApprovalMismatch,
                detail: "test".into(),
            })
        })
        .unwrap();
        assert_eq!(seen_rx.recv().unwrap(), Err(Code::ApprovalMismatch));
        settled(&i);
    }

    /// The policy file is read at each install: switching `agents.install` off (or on) needs no restart, as the capability, offered at
    /// each dial from the same file, needs none.
    #[test]
    fn the_policy_is_read_again_at_each_install() {
        let home = Home::with_list("policy", "1.2.3");
        let policy = home.0.join("policy");
        std::fs::write(&policy, "agents.install = off\n").unwrap();
        let i = home.installs(false).with_policy_file(policy.clone());
        let good = signed(&i, "1.2.3");
        let e = i.start_with(&good, |_, _| unreachable!()).unwrap_err();
        assert_eq!(e.code, ErrorCode::NodePolicyDenied);
        std::fs::write(&policy, "agents.install = on\n").unwrap();
        i.start_with(&good, |_, _| {
            Err(InstallError {
                code: Code::DownloadFailed,
                detail: "test".into(),
            })
        })
        .unwrap();
        settled(&i);
    }

    #[test]
    fn a_panicking_install_lets_go_of_the_slot() {
        let home = Home::with_list("panic", "1.2.3");
        let i = home.installs(false);
        let good = signed(&i, "1.2.3");
        i.start_with(&good, |_, _| panic!("install panicked"))
            .unwrap();
        settled(&i);
    }

    /// ADR-0142 item 6: when the list names a version below the one installed, going back to it starts only when the request names that
    /// version itself (the window's "Go back to X"); the same signature for "the list's version" is `downgrade`.
    #[test]
    fn going_back_starts_only_when_the_version_is_named() {
        let home = Home::with_list("goback", "1.0.0");
        let dir = inst::agents_dir(&home.0).join("fake-agent");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("current"), "2.0.0").unwrap();
        let i = home.installs(false);
        let list = i.packages(false).unwrap();
        assert_eq!(
            list.packages[0].state(),
            AgentPackageState::NewerThanAllowed
        );
        let named = signed(&i, "1.0.0");
        assert_eq!(
            i.plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: "1.0.0".into(),
                tree: false,
            })
            .unwrap()
            .action
            .unwrap()
            .change(),
            v1::AgentInstallChange::GoBack
        );
        let mut unnamed = named.clone();
        unnamed.version.clear();
        let e = i.start_with(&unnamed, |_, _| unreachable!()).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentInstallDowngrade);
        // Carried out of the install thread: a panic there would not fail the test.
        let (tx, rx) = std::sync::mpsc::channel();
        i.start_with(&named, move |_, replan| {
            let _ = tx.send(replan().is_ok());
            Err(InstallError {
                code: Code::DownloadFailed,
                detail: "test".into(),
            })
        })
        .unwrap();
        settled(&i);
        assert!(
            rx.recv().unwrap(),
            "the plan made again under the lock is approved too"
        );
    }

    /// ADR-0142 Amendment A: under a `range`, the list names the version this machine keeps below the installed one, and going back to
    /// it is a re-link of that folder, planned and signed with the program's hash as read; a folder changed after the plan is refused.
    #[test]
    fn going_back_to_a_kept_version_is_listed_planned_and_checked_again() {
        let home = Home::with_policy(
            "kept",
            "1.1.0",
            json!({"version_policy": "range", "min": "1.0.0", "max": "1.9.9"}),
        );
        let dir = inst::agents_dir(&home.0).join("fake-agent");
        let exe = format!("fake-agent{}", agora_platform::EXECUTABLE_SUFFIX);
        for v in ["1.0.0", "1.1.0"] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
            // As an install leaves them: the owner's only (a folder or file others could write is not offered).
            for d in [inst::agents_dir(&home.0), dir.clone(), dir.join(v)] {
                agora_platform::restrict_to_owner(&d).unwrap();
            }
            let program = format!("program {v}");
            agora_platform::write_private(&dir.join(v).join(&exe), program.as_bytes()).unwrap();
            // The record each install writes (who published it, the program's SHA-256).
            let sha = hex(ring::digest::digest(&ring::digest::SHA256, program.as_bytes()).as_ref());
            let key = hex(Ed25519KeyPair::from_seed_unchecked(&[2; 32])
                .unwrap()
                .public_key()
                .as_ref());
            agora_platform::write_private(
                &dir.join(v).join(".agora-origin"),
                format!("agora-origin-v1\nfake-official\n{key}\n{sha}\n").as_bytes(),
            )
            .unwrap();
        }
        std::fs::write(dir.join("current"), "1.1.0").unwrap();
        let i = home.installs(false);
        let list = i.packages(false).unwrap();
        assert_eq!(list.packages[0].kept_versions, ["1.0.0"]);
        let plan = i
            .plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: "1.0.0".into(),
                tree: false,
            })
            .unwrap();
        let action = plan.action.unwrap();
        assert_eq!(
            (
                action.installer.as_str(),
                action.url.as_str(),
                action.change()
            ),
            ("kept", "", v1::AgentInstallChange::GoBack)
        );
        let named = signed(&i, "1.0.0");
        // What the replan under the lock said, carried out of the install thread (a panic there would not fail the test).
        let (tx, rx) = std::sync::mpsc::channel();
        let said = tx.clone();
        i.start_with(&named, move |_, replan| {
            let _ = said.send(replan().map(|(p, _)| p.is_kept()));
            Err(InstallError {
                code: Code::VerifyFailed,
                detail: "test".into(),
            })
        })
        .unwrap();
        settled(&i);
        assert_eq!(
            rx.recv().unwrap(),
            Ok(true),
            "the same folder is approved under the lock"
        );
        let kept = dir.join("1.0.0").join(&exe);
        i.start_with(&named, move |_, replan| {
            std::fs::write(&kept, "changed after the plan").unwrap();
            let _ = tx.send(replan().map(|(p, _)| p.is_kept()));
            Err(InstallError {
                code: Code::NotOffered,
                detail: "version".into(),
            })
        })
        .unwrap();
        settled(&i);
        // Bytes that are no longer the ones its install recorded: nothing is approved.
        let refused = rx.recv().unwrap().unwrap_err();
        assert_eq!(
            (refused.code, refused.detail.as_str()),
            (Code::NotOffered, "version")
        );
        // A version the machine does not keep is not offered.
        let e = i
            .plan_result(&v1::AgentInstallPlan {
                name: "fake-agent".into(),
                version: "1.0.5".into(),
                tree: false,
            })
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentInstallNotOffered);
    }

    #[test]
    fn a_node_whose_policy_says_off_installs_nothing() {
        let home = Home::with_list("off", "1.2.3");
        let on = home.installs(false);
        let good = signed(&on, "1.2.3");
        let e = home
            .installs(true)
            .start_with(&good, |_, _| unreachable!())
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::NodePolicyDenied);
        assert!(format!("{e:?}").contains("install_off"));
        // The list and a plan stay readable.
        assert!(home.installs(true).packages(false).is_ok());
    }

    #[test]
    fn every_install_code_has_a_wire_code_in_the_agent_install_family() {
        for c in [
            Code::IndexInvalid,
            Code::NotApproved,
            Code::ApprovalMismatch,
            Code::DownloadFailed,
            Code::ChecksumMismatch,
            Code::SignatureInvalid,
            Code::DiskFull,
            Code::VerifyFailed,
            Code::Timeout,
            Code::UnsupportedPlatform,
            Code::ToolMissing,
            Code::InProgress,
            Code::Revoked,
            Code::Downgrade,
            Code::UnsupportedFormat,
            Code::NotOffered,
            Code::Conflict,
            Code::IoFailed,
        ] {
            assert!(wire_code(c).as_str().starts_with("agent.install."), "{c:?}");
        }
    }

    /// Only a refusal for want of rights says "needs admin"; another file system failure is said as one.
    #[test]
    fn only_a_rights_refusal_says_needs_admin() {
        let io = |detail: &str| InstallError {
            code: Code::IoFailed,
            detail: detail.into(),
        };
        assert_eq!(
            wire_code_of(&io("permissiondenied")),
            ErrorCode::AgentInstallNeedsAdmin
        );
        for other in ["uncategorized_5", "other_32", "notfound"] {
            let e = wire("fake-agent", &io(other));
            assert_eq!(e.code, ErrorCode::Internal, "{other}");
            assert!(format!("{e:?}").contains(other), "{e:?}");
        }
    }
}
