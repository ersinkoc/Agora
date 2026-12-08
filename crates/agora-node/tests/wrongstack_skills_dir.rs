//! ADR-0122 (M8.4, t-2398): the shared skills the node writes for a WrongStack agent sit where WrongStack reads them. WrongStack 1.8.3
//! reads `--skills-dir <folder>` as `<folder>/<name>/SKILL.md` (probed offline on 2026-12-08, `skills list --json`: each skill there is
//! listed with `"source": "extra"`, and none in the folder above it). The node writes `skills/<name>/<files>` for `layout =
//! "skills_folder"`, so the shipped manifest's flag must name that `skills/` folder, and that folder must hold the skills and nothing else.
//! No WrongStack runs here: the probe pins what it reads, this pins what the node writes and names.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agora_adapters::Manifest;
use agora_protocol::v1;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-ws-skills-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn skill(md: &str) -> v1::SkillDef {
    v1::SkillDef {
        description: "rules".into(),
        files: vec![
            v1::SkillFile {
                path: "SKILL.md".into(),
                content: md.as_bytes().to_vec(),
            },
            v1::SkillFile {
                path: "refs/style.md".into(),
                content: b"short".to_vec(),
            },
        ],
    }
}

#[test]
fn a_wrongstack_agent_is_pointed_at_the_folder_holding_its_skills_by_name() {
    let manifest_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents/wrongstack.toml");
    let manifest =
        Manifest::parse(&std::fs::read_to_string(manifest_path).expect("the shipped manifest"))
            .expect("it parses");
    let spec = manifest
        .skills
        .as_ref()
        .expect("wrongstack takes shared skills");
    let dir = scratch("dir").join("agent-1");
    let skills = vec![
        (
            "review".to_string(),
            skill("---\nname: review\ndescription: when reviewing\n---\nrules"),
        ),
        (
            "style".to_string(),
            skill("---\nname: style\ndescription: when styling\n---\nrules"),
        ),
    ];
    agora_node::shared_items::write_skills(&dir, spec.layout, &skills)
        .expect("the node writes the folder");
    let argv =
        agora_node::shared_items::skills_flag(spec, &dir, "agent-1").expect("the flag expands");
    assert_eq!(argv.len(), 2, "{argv:?}");
    assert_eq!(argv[0], "--skills-dir");
    // What WrongStack reads: `<folder>/<name>/SKILL.md`, the whole skill beside it.
    let folder = PathBuf::from(&argv[1]);
    for (name, _) in &skills {
        let md = std::fs::read_to_string(folder.join(name).join("SKILL.md"))
            .expect("SKILL.md where WrongStack reads it");
        assert!(md.starts_with(&format!("---\nname: {name}\n")), "{md}");
        assert_eq!(
            std::fs::read(folder.join(name).join("refs/style.md")).unwrap(),
            b"short"
        );
    }
    // The folder named holds the skills and nothing else (WrongStack would read anything else there as a skill folder too).
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["review", "style"]);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
