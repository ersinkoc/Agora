//! ADR-0197 section 2 (slice b3c, t-11275): what a job of an agent gets in its environment, by provenance. A job is the agent's own
//! command, so it never gets more than its agent did; and it is a build or a test, not the agent, so it gets nothing the node added
//! for the agent's run: the kind's credentials, an account's folder, the report and open-url sockets and tokens, the host's
//! variables, the mesh's. What it gets is the node's own environment less what the agent's launch took away and less every name the
//! node set for that run, then the kind's own variables (its manifest's `[process.env]`) and, for a confined run, the confinement's
//! own temp folder. A structured agent (an adapter) starts from a clean environment: the node's variables its adapter's launch passes
//! on (`agora_adapters::host::inheritable`, the one rule both use), then the kind's own `[adapter] env` and a confined run's temp,
//! never its logins. A run's recipe is also kept in the node's data (`<data>/jobs/env/<agent>`, the owner's alone) while jobs are on,
//! so the next node, taking up the same run the holder kept, gives its jobs the same environment ([`keep`], [`kept`]); the file is
//! read as untrusted input.

use std::ffi::OsString;
use std::path::Path;

/// The temp folder variables a confined run is given (its private temp, inside what it may write).
const TEMP_NAMES: [&str; 3] = ["TMPDIR", "TEMP", "TMP"];
/// What a terminal agent's job never takes from the node's environment, whatever it holds: macOS removes the loader's `DYLD_*` from
/// every program started through a protected shell (`/bin/sh`, as a terminal agent is) and that shell drops `OLDPWD`, so a job,
/// started directly, would get them where its agent did not; and `PWD`/`OLDPWD` are a shell's record of the node's own folders, never
/// the job's (it starts in the agent's checkout). Elsewhere the loader names mean nothing.
const NEVER_INHERITED: [&str; 3] = ["DYLD_*", "OLDPWD", "PWD"];
/// What a launch may set that the agent needs to run at all, kept as the launch set it (the open-url launcher puts its folder first in
/// `PATH`): a job gets the agent's own value, never none.
const KEPT_FROM_LAUNCH: [&str; 2] = ["PATH", "HOME"];

/// What a job's environment starts from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Base {
    /// The node's whole environment, as a terminal agent's launch inherits it.
    #[default]
    Inherit,
    /// Only the node's variables an adapter's launch passes on (`confined`: as a confined adapter's does), as an adapter starts.
    Clean { confined: bool },
}

/// How a job's environment is made from the node's own, for one agent's launch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipe {
    /// What it starts from.
    pub base: Base,
    /// Names taken out of the node's environment: what the launch took away, and every name the node set for the run that is not
    /// added back below (so an inherited copy of it never reaches the job either).
    pub remove: Vec<String>,
    /// What is set on top: the kind's own variables, and a confined run's own temp.
    pub add: Vec<(String, String)>,
}

impl Recipe {
    /// The recipe of a launch: `manifest` the kind's own variables, `confined` whether the run is confined, `env` and `env_remove` the
    /// launch's final ones (what the run was given on top of the node's environment, and what it took out of it).
    pub fn of_launch(
        manifest: &[(String, String)],
        confined: bool,
        env: &[(String, String)],
        env_remove: &[String],
    ) -> Self {
        let mut add: Vec<(String, String)> = manifest.to_vec();
        for (k, v) in env {
            let keep = KEPT_FROM_LAUNCH.contains(&k.as_str())
                || (confined && TEMP_NAMES.contains(&k.as_str()));
            if keep {
                add.retain(|(a, _)| a != k);
                add.push((k.clone(), v.clone()));
            }
        }
        let mut remove = env_remove.to_vec();
        remove.extend(NEVER_INHERITED.iter().map(|n| n.to_string()));
        for (k, _) in env {
            if !add.iter().any(|(a, _)| a == k) && !remove.contains(k) {
                remove.push(k.clone());
            }
        }
        Self {
            base: Base::Inherit,
            remove,
            add,
        }
    }

    /// The recipe of an adapter's launch: `kind_env` the kind's own `[adapter] env`, less every name in `logins` (its credential
    /// variables, its account's, the names the node scrubs for the kind: a job never gets a login, even one the kind's file names),
    /// `confined` whether it runs confined and `temp` the confined run's own temp folder.
    pub fn of_adapter(
        kind_env: &[(String, String)],
        logins: &[String],
        confined: bool,
        temp: Option<&str>,
    ) -> Self {
        let mut add: Vec<(String, String)> = kind_env
            .iter()
            .filter(|(k, _)| !agora_platform::env_removed(k.as_ref(), logins))
            .cloned()
            .collect();
        if let Some(temp) = temp.filter(|_| confined) {
            for name in TEMP_NAMES {
                add.retain(|(a, _)| !same_name(a, name));
                add.push((name.into(), temp.into()));
            }
        }
        Self {
            base: Base::Clean { confined },
            remove: logins.to_vec(),
            add,
        }
    }

    /// A job's variables from `node` (this node's own environment): less what the recipe removes and less any name the node owns
    /// (`AGORA_*`), then what it adds. A variable that is not UTF-8 is left out (a job's variables are text, as a held agent's are).
    pub fn compose(
        &self,
        node: impl Iterator<Item = (OsString, OsString)>,
    ) -> Vec<(String, String)> {
        let mut env: Vec<(String, String)> = Vec::new();
        for (k, v) in node {
            if agora_platform::env_removed(&k, &self.remove) {
                continue;
            }
            if let Base::Clean { confined } = self.base {
                let passed = k
                    .to_str()
                    .is_some_and(|n| agora_adapters::host::inheritable(n, confined));
                if !passed {
                    continue;
                }
            }
            if let (Ok(k), Ok(v)) = (k.into_string(), v.into_string()) {
                env.push((k, v));
            }
        }
        for (k, v) in &self.add {
            env.retain(|(a, _)| !same_name(a, k));
            env.push((k.clone(), v.clone()));
        }
        env.retain(|(k, _)| !k.starts_with("AGORA_"));
        env
    }
}

/// The kept file's largest size, its entries' count and a name's length: far above any real recipe, low enough to read at once.
const KEPT_MAX_BYTES: u64 = 64 * 1024;
const KEPT_MAX_ENTRIES: usize = 512;
const KEPT_MAX_NAME: usize = 256;

/// A recipe as it is kept across a node restart, version 1: its own type, so a change to [`Recipe`] never changes the file silently.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptV1 {
    v: u32,
    /// The run it belongs to: 32 lowercase hex.
    run: String,
    /// `inherit`, `clean` or `clean-confined`.
    base: String,
    remove: Vec<String>,
    add: Vec<(String, String)>,
}

/// Why a kept file was not taken: it is then removed, and the reason logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptRefused {
    /// It could not be read as the owner's own private regular file of at most [`KEPT_MAX_BYTES`].
    File,
    /// Not version 1, not its shape, or a name or value a job may not take.
    Content,
    /// Another run's.
    OtherRun,
}

fn hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `name` may be a variable's name in a kept recipe (or, in `remove`, a pattern ending in `*`): not empty, no `=` or NUL, short.
fn kept_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= KEPT_MAX_NAME && !name.contains(['=', '\0'])
}

/// Keeps `recipe` as the one of `agent`'s run `run` in the node's data, written aside and renamed over the last (the owner's alone).
pub fn keep(data: &Path, agent: &str, run: &[u8; 16], recipe: &Recipe) -> std::io::Result<()> {
    if !super::run::agent_name_ok(agent) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let base = match recipe.base {
        Base::Inherit => "inherit",
        Base::Clean { confined: false } => "clean",
        Base::Clean { confined: true } => "clean-confined",
    };
    let kept = KeptV1 {
        v: 1,
        run: hex(run),
        base: base.into(),
        remove: recipe.remove.clone(),
        add: recipe.add.clone(),
    };
    let text = serde_json::to_vec(&kept).map_err(std::io::Error::other)?;
    let folder = super::run::kept_folder(data)?;
    agora_platform::write_private_quick(&folder.join(agent), &text)
}

/// The recipe kept for `agent`'s run `run`: `Ok(None)` when none is kept, a refusal when the file is not one this node wrote for that
/// run (the caller removes it). `logins` (the node's current login names for the agent's kind) are always added to what it removes, so
/// a file kept by an earlier node, or edited since, never gives a job a name this node would take out.
pub fn kept(
    data: &Path,
    agent: &str,
    run: &[u8; 16],
    logins: &[String],
) -> Result<Option<Recipe>, KeptRefused> {
    if !super::run::agent_name_ok(agent) {
        return Err(KeptRefused::Content);
    }
    let Ok(folder) = super::run::kept_folder(data) else {
        return Ok(None);
    };
    let path = folder.join(agent);
    let bytes = match agora_platform::read_private_file(&path, KEPT_MAX_BYTES) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(KeptRefused::File),
    };
    let k: KeptV1 = serde_json::from_slice(&bytes).map_err(|_| KeptRefused::Content)?;
    let base = match k.base.as_str() {
        "inherit" => Base::Inherit,
        "clean" => Base::Clean { confined: false },
        "clean-confined" => Base::Clean { confined: true },
        _ => return Err(KeptRefused::Content),
    };
    let shape = k.v == 1
        && k.run.len() == 32
        && k.run
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && k.remove.len() <= KEPT_MAX_ENTRIES
        && k.add.len() <= KEPT_MAX_ENTRIES
        && k.remove.iter().all(|n| kept_name_ok(n))
        && k.add
            .iter()
            .all(|(n, v)| kept_name_ok(n) && !n.ends_with('*') && !v.contains('\0'));
    if !shape {
        return Err(KeptRefused::Content);
    }
    if k.run != hex(run) {
        return Err(KeptRefused::OtherRun);
    }
    let mut remove = k.remove;
    for name in logins {
        if !remove.contains(name) {
            remove.push(name.clone());
        }
    }
    // A login the file adds is taken out as well: it never reaches a job, whoever wrote the file.
    let add = k
        .add
        .into_iter()
        .filter(|(n, _)| !agora_platform::env_removed(n.as_ref(), logins))
        .collect();
    Ok(Some(Recipe { base, remove, add }))
}

/// Removes `agent`'s kept recipe (one refused, or of a run that is over).
pub fn forget_kept(data: &Path, agent: &str) {
    if !super::run::agent_name_ok(agent) {
        return;
    }
    if let Ok(folder) = super::run::kept_folder(data) {
        let _ = agora_platform::ConfinedDir::open_root(&folder)
            .and_then(|d| d.remove_file(agent.as_ref()));
    }
}

/// t-12146: at the real end of `agent`'s run `run` (a stop, its process's own end), removes its kept recipe if it is that run's: the
/// file is named by the agent, so one a later run of it wrote (a restart's launch) stays. One look first, so an agent with none (jobs
/// off at its launch) makes no folder and opens nothing; a file this node did not write goes, as at a take-up.
pub fn forget_kept_of(data: &Path, agent: &str, run: &[u8; 16]) {
    if !super::run::agent_name_ok(agent)
        || std::fs::symlink_metadata(data.join("jobs").join("env").join(agent)).is_err()
    {
        return;
    }
    match kept(data, agent, run, &[]) {
        Ok(None) | Err(KeptRefused::OtherRun) => {}
        Ok(Some(_)) | Err(KeptRefused::File | KeptRefused::Content) => forget_kept(data, agent),
    }
}

/// At a node's start, once it has taken up the runs the holder kept: every kept file but those of agents to `keep` (the runs it took up with
/// their recipe) goes, a temporary one a crash left included. So at a start the folder holds no more than the agents running. While the
/// node runs, a run's real end (a stop, its process's own end) removes its file ([`forget_kept_of`]); a node that stops removes
/// none, since the runs of the agents it lets go go on in the holder.
pub fn sweep_kept(data: &Path, keep: impl Fn(&str) -> bool) {
    let Ok(folder) = super::run::kept_folder(data) else {
        return;
    };
    let Ok(dir) = agora_platform::ConfinedDir::open_root(&folder) else {
        return;
    };
    let mut gone = Vec::new();
    let _ = dir.visit(|item| {
        if !item.name.to_str().is_some_and(&keep) {
            gone.push(item.name.clone());
        }
        std::ops::ControlFlow::Continue(())
    });
    for name in gone {
        let _ = dir.remove_file(&name);
    }
}

/// Whether two variable names are one by the platform's rule (Windows ignores case).
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    agora_platform::env_removed(a.as_ref(), &[b.to_string()])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect()
    }

    /// What the node set for an agent's run never reaches its job, inherited or not: a job gets the node's environment less those
    /// names, the kind's own variables and a confined run's temp.
    #[test]
    fn a_job_gets_the_kinds_variables_and_nothing_the_node_set_for_the_run() {
        let manifest = pairs(&[("KIND_VAR", "m")]);
        let launch = pairs(&[
            ("KIND_VAR", "m"),
            ("ANTHROPIC_API_KEY", "secret-from-store"),
            ("AGORA_REPORT_TOKEN", "tok"),
            ("BROWSER", "/node/open"),
            ("TMPDIR", "/wt/.agora-tmp"),
            ("PATH", "/node/shims:/usr/bin"),
        ]);
        let removed = vec!["OTHER_KIND_KEY".to_string(), "CLAUDE_CODE_*".to_string()];
        let node = [
            ("PATH", "/usr/bin"),
            ("ANTHROPIC_API_KEY", "inherited"),
            ("OTHER_KIND_KEY", "x"),
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("AGORA_HOME", "/h"),
            ("TMPDIR", "/tmp"),
            ("DYLD_FALLBACK_LIBRARY_PATH", "/lib"),
            ("OLDPWD", "/home/u/before"),
            ("PWD", "/home/u/node"),
        ]
        .map(|(a, b)| (OsString::from(a), OsString::from(b)));
        for confined in [false, true] {
            let r = Recipe::of_launch(&manifest, confined, &launch, &removed);
            let job = r.compose(node.clone().into_iter());
            let has = |k: &str| job.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
            assert_eq!(
                has("PATH"),
                Some("/node/shims:/usr/bin"),
                "the launch's own PATH"
            );
            assert_eq!(has("KIND_VAR"), Some("m"));
            for gone in [
                "ANTHROPIC_API_KEY",
                "AGORA_REPORT_TOKEN",
                "BROWSER",
                "OTHER_KIND_KEY",
                "CLAUDE_CODE_CHILD_SESSION",
                "AGORA_HOME",
                // macOS takes it from every program a protected shell starts, so a terminal agent never has it.
                "DYLD_FALLBACK_LIBRARY_PATH",
                // A shell's record of the node's folders, not the job's (and macOS's shell drops OLDPWD).
                "OLDPWD",
                "PWD",
            ] {
                assert_eq!(has(gone), None, "{gone} (confined: {confined})");
            }
            // A confined run's temp is its own; an unconfined job's is not the node's choice for the agent, so it has none set.
            assert_eq!(has("TMPDIR"), confined.then_some("/wt/.agora-tmp"));
        }
    }

    /// An adapter's job: only the node's variables its adapter's launch passes on, the kind's own (never a login, even one the kind's
    /// file names) and a confined run's temp; never `AGORA_*`.
    #[test]
    fn an_adapters_job_starts_clean_and_never_gets_a_login() {
        let kind = pairs(&[("KIND_VAR", "k"), ("ANTHROPIC_API_KEY", "named-by-kind")]);
        let logins = vec!["ANTHROPIC_API_KEY".to_string(), "CODEX_HOME".to_string()];
        let node = [
            ("PATH", "/usr/bin"),
            ("HOME", "/home/u"),
            ("LANG", "C.UTF-8"),
            ("ANTHROPIC_API_KEY", "inherited"),
            ("SSH_AUTH_SOCK", "/run/agent"),
            ("SOME_TOOL_TOKEN", "t"),
            ("AGORA_HOME", "/h"),
            ("TMPDIR", "/tmp"),
        ]
        .map(|(a, b)| (OsString::from(a), OsString::from(b)));
        for confined in [false, true] {
            let r = Recipe::of_adapter(&kind, &logins, confined, Some("/wt/.agora-tmp"));
            let job = r.compose(node.clone().into_iter());
            let has = |k: &str| job.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
            assert_eq!(has("PATH"), Some("/usr/bin"));
            assert_eq!(has("HOME"), Some("/home/u"));
            assert_eq!(has("LANG"), Some("C.UTF-8"));
            assert_eq!(has("KIND_VAR"), Some("k"));
            for gone in [
                "ANTHROPIC_API_KEY",
                "SSH_AUTH_SOCK",
                "SOME_TOOL_TOKEN",
                "AGORA_HOME",
            ] {
                assert_eq!(has(gone), None, "{gone} (confined: {confined})");
            }
            // Confined: its own temp; not: the user's, as its adapter keeps it.
            let temp = if confined { "/wt/.agora-tmp" } else { "/tmp" };
            assert_eq!(has("TMPDIR"), Some(temp), "confined: {confined}");
            // Every name is one the adapter's own launch passes on, or one the recipe adds.
            for (k, _) in &job {
                assert!(
                    agora_adapters::host::inheritable(k, confined)
                        || r.add.iter().any(|(a, _)| a == k),
                    "{k}"
                );
            }
        }
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-kept-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A kept file of version 1 as this node writes it: never edited, so a change to the format shows here (agent-249's S2).
    const V1: &str = r#"{"v":1,"run":"01010101010101010101010101010101","base":"clean-confined","remove":["OLD_KEY"],"add":[["KIND_VAR","k"],["TMPDIR","/wt/.agora-tmp"]]}"#;

    /// A kept recipe reads back as written, for its own run only, and the node's current logins are always taken out of it.
    #[test]
    fn a_kept_recipe_is_read_back_for_its_run_with_the_current_logins_taken_out() {
        let data = scratch("v1");
        let folder = super::super::run::kept_folder(&data).unwrap();
        agora_platform::write_private_quick(&folder.join("agent-1"), V1.as_bytes()).unwrap();
        let logins = vec!["NEW_KEY".to_string(), "KIND_VAR".to_string()];
        let r = kept(&data, "agent-1", &[1; 16], &logins).unwrap().unwrap();
        assert_eq!(r.base, Base::Clean { confined: true });
        assert!(
            r.remove.contains(&"OLD_KEY".to_string()) && r.remove.contains(&"NEW_KEY".to_string())
        );
        assert_eq!(
            r.add,
            pairs(&[("TMPDIR", "/wt/.agora-tmp")]),
            "a login the file adds is taken out"
        );
        assert_eq!(
            kept(&data, "agent-1", &[2; 16], &[]),
            Err(KeptRefused::OtherRun)
        );
        assert_eq!(kept(&data, "agent-3", &[1; 16], &[]), Ok(None));
        // What this node writes reads back the same.
        let mine = Recipe::of_adapter(&pairs(&[("K", "v")]), &[], false, None);
        keep(&data, "agent-4", &[4; 16], &mine).unwrap();
        assert_eq!(kept(&data, "agent-4", &[4; 16], &[]), Ok(Some(mine)));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A kept file is untrusted input (an agent that is not confined runs as the node's user): anything but a version 1 recipe of
    /// sane names and values is refused, so the caller removes it.
    #[test]
    fn a_kept_file_that_is_not_one_this_node_wrote_is_refused() {
        let data = scratch("bad");
        let folder = super::super::run::kept_folder(&data).unwrap();
        let bad = [
            V1.replace(r#""v":1"#, r#""v":2"#),
            V1.replace("clean-confined", "root"),
            V1.replace("OLD_KEY", "A=B"),
            V1.replace("OLD_KEY", "A\\u0000B"),
            V1.replace("/wt/.agora-tmp", "x\\u0000y"),
            V1.replace("01010101010101010101010101010101", "0101"),
            V1.replace(r#""remove""#, r#""extra":1,"remove""#),
            // A level is never read from this file (the session ledger says how a run was launched).
            V1.replace(r#""remove""#, r#""level":"off","remove""#),
            format!("{{\"v\":1,\"run\":\"{}\",\"base\":\"inherit\",\"remove\":[],\"add\":[[\"K*\",\"v\"]]}}", "01".repeat(16)),
            "not json".to_string(),
        ];
        for text in bad {
            agora_platform::write_private_quick(&folder.join("agent-1"), text.as_bytes()).unwrap();
            assert_eq!(
                kept(&data, "agent-1", &[1; 16], &[]),
                Err(KeptRefused::Content),
                "{text}"
            );
        }
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(70 * 1024));
        agora_platform::write_private_quick(&folder.join("agent-1"), big.as_bytes()).unwrap();
        assert_eq!(
            kept(&data, "agent-1", &[1; 16], &[]),
            Err(KeptRefused::File),
            "over the size cap"
        );
        assert_eq!(
            kept(&data, "../agent-1", &[1; 16], &[]),
            Err(KeptRefused::Content)
        );
        assert!(keep(&data, "x/agent-1", &[1; 16], &Recipe::default()).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }
}
