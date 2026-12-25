//! t-15503: `agora manifests older` and `agora manifests set-aside KIND`. A file in the manifests folder whose kind is a built-in one
//! replaces it (docs/specs/agent-manifest.md, "Where agent kinds come from"); one older than the built-in manifest, which the person
//! changed (an unchanged copy of a shipped one no longer replaces it: `agora_node::manifests::passed_over`), is named here, and
//! `set-aside` renames it so the built-in one is used again. The file is never deleted and never written over another one.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::manifests::{Loaded, Source};

use crate::{home, Opts, Say};

/// One folder file that replaces a built-in kind with an older manifest: its kind, file, its version and the built-in one.
pub(crate) struct Older {
    pub kind: String,
    pub file: PathBuf,
    pub from: String,
    pub shipped: String,
}

pub(crate) fn manifests_dir(o: &Opts) -> PathBuf {
    o.manifests
        .clone()
        .unwrap_or_else(|| home().join("manifests"))
}

/// The folder files of `dir` that replace a built-in kind with an older manifest, sorted by kind.
pub(crate) fn older_in(dir: &Path) -> Vec<Older> {
    let (loaded, _) = agora_node::manifests::load(dir);
    let built: Vec<agora_adapters::manifest::Manifest> = agora_node::manifests::BUILT_IN
        .iter()
        .filter_map(|(_, text)| agora_adapters::manifest::Manifest::parse(text).ok())
        .collect();
    loaded
        .into_iter()
        .filter_map(|l: Loaded| {
            let Source::Folder(file) = l.source else {
                return None;
            };
            let shipped = built.iter().find(|b| b.kind == l.manifest.kind)?;
            agora_node::manifests::version_older(&l.manifest.version, &shipped.version).then(|| {
                Older {
                    kind: l.manifest.kind,
                    file,
                    from: l.manifest.version,
                    shipped: shipped.version.clone(),
                }
            })
        })
        .collect()
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `agora manifests older [--json]`: each folder file that replaces a built-in kind with an older manifest. `--json` is for
/// `agora update`, which asks the newly installed program (only it knows its own built-in versions): `[{kind, file, from, shipped}]`,
/// the file by its name only.
pub fn older(say: &Say, o: &Opts) -> ExitCode {
    let found = older_in(&manifests_dir(o));
    if o.json {
        let list: Vec<serde_json::Value> = found
            .iter()
            .map(|f| {
                serde_json::json!({"kind": f.kind, "file": file_name(&f.file), "from": f.from, "shipped": f.shipped})
            })
            .collect();
        println!("{}", serde_json::Value::Array(list));
        return ExitCode::SUCCESS;
    }
    if found.is_empty() {
        say.out(key!("cli-manifests-older-none"), &[]);
    }
    for f in &found {
        say.out(
            key!("cli-manifests-older"),
            &[
                ("kind", f.kind.clone().into()),
                ("file", file_name(&f.file).into()),
                ("from", f.from.clone().into()),
                ("shipped", f.shipped.clone().into()),
            ],
        );
    }
    ExitCode::SUCCESS
}

/// The name the file of version `version` is set aside under: `<file>.older-<version>`, with `-2`, `-3`… after it while that name is
/// taken. Not a `.toml` file, so the folder never reads it again.
fn aside_name(file: &Path, version: &str, n: u32) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".older-{version}"));
    if n > 1 {
        name.push(format!("-{n}"));
    }
    PathBuf::from(name)
}

/// Moves `file` to the first free [`aside_name`]: linked under the new name (which fails when that name exists, so nothing is ever
/// written over) and then removed under the old one.
fn set_file_aside(file: &Path, version: &str) -> std::io::Result<PathBuf> {
    for n in 1..=100 {
        let to = aside_name(file, version, n);
        match std::fs::hard_link(file, &to) {
            Ok(()) => {
                std::fs::remove_file(file)?;
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free name",
    ))
}

/// `agora manifests set-aside KIND`: renames the folder file of KIND that replaces the built-in kind with an older manifest, so the
/// built-in one is used. Refused (exit 1) for a kind with no such file, also when its file is as new as the built-in one or newer.
pub fn set_aside(say: &Say, o: &Opts) -> ExitCode {
    let Some(kind) = o.positional.first() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let Some(found) = older_in(&manifests_dir(o))
        .into_iter()
        .find(|f| &f.kind == kind)
    else {
        say.err(
            key!("cli-manifests-set-aside-none"),
            &[("kind", kind.clone().into())],
        );
        return ExitCode::from(1);
    };
    match set_file_aside(&found.file, &found.from) {
        Ok(to) => {
            say.out(
                key!("cli-manifests-set-aside"),
                &[
                    ("kind", found.kind.into()),
                    ("file", file_name(&found.file).into()),
                    ("aside", file_name(&to).into()),
                    ("shipped", found.shipped.into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(
                key!("cli-manifests-set-aside-failed"),
                &[
                    ("file", file_name(&found.file).into()),
                    ("reason", e.to_string().into()),
                ],
            );
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_set_aside_under_a_free_name_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("agora-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("codex.toml");
        std::fs::write(&file, "old").unwrap();
        let taken = aside_name(&file, "2026.11.1", 1);
        std::fs::write(&taken, "someone's").unwrap();
        let to = set_file_aside(&file, "2026.11.1").unwrap();
        assert_eq!(to, aside_name(&file, "2026.11.1", 2));
        assert!(!file.exists());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "someone's");
        assert!(to.extension().is_none_or(|x| x != "toml"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
