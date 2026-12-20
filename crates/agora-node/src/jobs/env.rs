//! ADR-0197 section 2 (slice b3c, t-11275): what a job of an agent gets in its environment, by provenance. A job is the agent's own
//! command, so it never gets more than its agent did; and it is a build or a test, not the agent, so it gets nothing the node added
//! for the agent's run: the kind's credentials, an account's folder, the report and open-url sockets and tokens, the host's
//! variables, the mesh's. What it gets is the node's own environment less what the agent's launch took away and less every name the
//! node set for that run, then the kind's own variables (its manifest's `[process.env]`) and, for a confined run, the confinement's
//! own temp folder. The recipe is kept in memory only, never written anywhere.

use std::ffi::OsString;

/// The temp folder variables a confined run is given (its private temp, inside what it may write).
const TEMP_NAMES: [&str; 3] = ["TMPDIR", "TEMP", "TMP"];
/// What a launch may set that the agent needs to run at all, kept as the launch set it (the open-url launcher puts its folder first in
/// `PATH`): a job gets the agent's own value, never none.
const KEPT_FROM_LAUNCH: [&str; 2] = ["PATH", "HOME"];

/// How a job's environment is made from the node's own, for one agent's launch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipe {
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
        for (k, _) in env {
            if !add.iter().any(|(a, _)| a == k) && !remove.contains(k) {
                remove.push(k.clone());
            }
        }
        Self { remove, add }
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
            if let (Ok(k), Ok(v)) = (k.into_string(), v.into_string()) {
                env.push((k, v));
            }
        }
        for (k, v) in &self.add {
            env.retain(|(a, _)| a != k);
            env.push((k.clone(), v.clone()));
        }
        env.retain(|(k, _)| !k.starts_with("AGORA_"));
        env
    }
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
            ] {
                assert_eq!(has(gone), None, "{gone} (confined: {confined})");
            }
            // A confined run's temp is its own; an unconfined job's is not the node's choice for the agent, so it has none set.
            assert_eq!(has("TMPDIR"), confined.then_some("/wt/.agora-tmp"));
        }
    }
}
