//! ADR-0122 Amendment B decision 5: the probe of a Codex version, against `agora-fake-agent`'s `--version` and `app-server` (never a
//! real Codex). A version loads the node's plugins only when the flag enables the probe's plugin and nothing lists it without the
//! flag; the result is kept per version, and a version whose probe failed gives no skill.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};

use agora_adapters::manifest::{SkillsLayout, SkillsSpec};
use agora_node::codex_probe;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-codex-probe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The Codex manifest's flag for the probe's plugin.
fn flag() -> Vec<String> {
    let spec = SkillsSpec {
        layout: SkillsLayout::CodexPluginCache,
        flag: vec![
            "-c".into(),
            r#"plugins={"{plugin_id}"={enabled=true}}"#.into(),
        ],
        env: None,
    };
    agora_adapters::inject::plugin_args(&spec, &codex_probe::plugin_id()).unwrap()
}

/// The fake agent copied under `name` (keeping its extension), which picks how its `app-server` lists plugins.
fn fake_named(dir: &Path, name: &str) -> String {
    let fake = fake_agent_bin::path_buf();
    let mut to = dir.join(name);
    if let Some(ext) = fake.extension() {
        to.set_extension(ext);
    }
    std::fs::copy(&fake, &to).unwrap();
    to.to_string_lossy().into_owned()
}

#[test]
fn a_codex_version_loads_skills_only_when_its_flag_enables_the_plugin_and_nothing_else_does() {
    let d = temp("versions");
    let fake = fake_agent_bin::path_buf().to_string_lossy().into_owned();
    assert_eq!(
        codex_probe::version(&fake).as_deref(),
        Some("codex-cli 0.0.0-fake")
    );
    assert!(codex_probe::loads(&fake, &flag(), &d.join("ok")));
    assert!(!d.join("ok").exists(), "the scratch homes are removed");
    // A flag that enables nothing: the plugin is not listed.
    assert!(!codex_probe::loads(&fake, &[], &d.join("no-flag")));
    // A Codex that lists every cached plugin would give an agent's skills to the person's other sessions.
    let all = fake_named(&d, "codex-lists-all");
    assert!(!codex_probe::loads(&all, &flag(), &d.join("all")));
    // A Codex that loads no plugin from its cache.
    let none = fake_named(&d, "codex-lists-none");
    assert!(!codex_probe::loads(&none, &flag(), &d.join("none")));
    // A program that is not there says no version and loads nothing.
    let missing = d.join("no-such-codex").to_string_lossy().into_owned();
    assert_eq!(codex_probe::version(&missing), None);
    assert!(!codex_probe::loads(&missing, &flag(), &d.join("missing")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_node_keeps_each_versions_probe() {
    let d = temp("kept");
    let shared = agora_node::shared_items::SharedItems::open_with(
        &d,
        "n1",
        Box::new(|_, _, _, _| false),
        agora_node::shared_items::SharePolicy::default(),
    );
    let fake = fake_agent_bin::path_buf().to_string_lossy().into_owned();
    assert!(shared.codex_skills_load(&fake, &flag()));
    let kept = std::fs::read_to_string(
        d.join(agora_node::shared_items::DIR)
            .join("codex-probes.json"),
    )
    .unwrap();
    assert_eq!(kept, r#"[["codex-cli 0.0.0-fake",true]]"#);
    // Kept: a second launch of the same version is not probed again, even with a flag that would fail.
    assert!(shared.codex_skills_load(&fake, &[]));
    // And read back by a node started later.
    let again = agora_node::shared_items::SharedItems::open_with(
        &d,
        "n1",
        Box::new(|_, _, _, _| false),
        agora_node::shared_items::SharePolicy::default(),
    );
    assert!(again.codex_skills_load(&fake, &[]));
    let _ = std::fs::remove_dir_all(&d);
}
