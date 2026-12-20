//! ADR-0197 section 2 (slice b3c, t-11275): what a job of an agent gets in its environment, by provenance. A job is the agent's own
//! command, so it never gets more than its agent did; and it is a build or a test, not the agent, so it gets nothing the node added
//! for the agent's run: the kind's credentials, an account's folder, the report and open-url sockets and tokens, the host's
//! variables, the mesh's. What it gets is the node's own environment less what the agent's launch took away and less every name the
//! node set for that run, then the kind's own variables (its manifest's `[process.env]`) and, for a confined run, the confinement's
//! own temp folder. A structured agent (an adapter) starts from a clean environment: the node's variables its adapter's launch passes
//! on (`agora_adapters::host::inheritable`, the one rule both use), then the kind's own `[adapter] env` and a confined run's temp,
//! never its logins. The recipe is kept in memory only, never written anywhere.

use std::ffi::OsString;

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

/// Whether two variable names are one by the platform's rule (Windows ignores case).
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    agora_platform::env_removed(a.as_ref(), &[b.to_string()])
}

#[cfg(test)]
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
}
