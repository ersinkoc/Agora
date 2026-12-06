//! ADR-0117 Amendment A (step 6, S2): the node's side of the signed detection-rule list. This is the one place that reads the
//! owner's `manifests.updates` policy for it: with the policy off (the default) the list is neither kept nor read, whatever a release
//! or the hub brings. With it on, the kept list (`agent_install::kept_rules_list`) is checked under this machine's pinned release
//! key and its own record every time the node loads its manifests, so a list that ran out since leaves the built-in rules in force.
//! What a usable list changes is `crate::manifests::load_with`'s: newer rule sections over a built-in kind, and nothing else.
//!
//! A list that is refused never stops the built-in manifests from loading: [`kept`] returns what to say about it, and the manifests
//! load as if there were none.

use std::path::Path;

use agora_adapters::agent_install::{self as inst, Code, InstallError};
use agora_adapters::rules_update::RulesList;

/// The detection-rule list this machine uses now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// `manifests.updates` is off: nothing is read.
    Off,
    /// On, and no list is kept yet.
    NoList,
    /// On, and the kept list is not used: the detail word says why (`agent.install.index_invalid` with `release_key`, `expired`,
    /// `rollback`, `list_state_unreadable`, `signature`, `malformed`, ...).
    Refused(InstallError),
    /// On, and the kept list opened.
    List(RulesList),
}

impl Kept {
    /// The list to lay over the built-in kinds, when there is one to use.
    pub fn list(&self) -> Option<&RulesList> {
        match self {
            Kept::List(l) => Some(l),
            _ => None,
        }
    }
}

fn refused(detail: &str) -> InstallError {
    InstallError {
        code: Code::IndexInvalid,
        detail: detail.into(),
    }
}

/// The kept list under the policy `on`, for `<AGORA_HOME>` `home` at `now_ms`. Read only: nothing is written, not even the record.
/// The release key is the pinned one (`<AGORA_HOME>/release-key`, else the program's own); a pin file that is not a key refuses the
/// list (`release_key`), never falling back to the built-in key.
pub fn kept(on: bool, home: &Path, now_ms: u64) -> Kept {
    if !on {
        return Kept::Off;
    }
    if std::fs::symlink_metadata(inst::rules_list_path(home)).is_err() {
        return Kept::NoList;
    }
    let Some(key) = crate::agent_installs::release_key(home) else {
        return Kept::Refused(refused("release_key"));
    };
    match inst::kept_rules_list(home, &key, now_ms) {
        Ok(list) => Kept::List(list),
        Err(e) if e.detail == "no_list" => Kept::NoList,
        Err(e) => Kept::Refused(e),
    }
}

/// Keeps a detection-rule list the node was handed (a release's two files, or its hub's copy) under the policy `on`: with it off,
/// `Ok(None)` and nothing is written, neither the list nor its record. With it on, the list is kept only when it opens under the
/// pinned release key against this machine's record (`agent_install::keep_rules_list`), and the kept one stays as it was otherwise.
pub fn keep(
    on: bool,
    home: &Path,
    payload: &str,
    sig: &str,
    now_ms: u64,
) -> Result<Option<RulesList>, InstallError> {
    if !on {
        return Ok(None);
    }
    let Some(key) = crate::agent_installs::release_key(home) else {
        return Err(refused("release_key"));
    };
    inst::keep_rules_list(home, payload, sig, &key, now_ms).map(Some)
}

/// One line for the node's log when it starts, for a list it does not use; nothing when it uses one, keeps none or is off.
pub fn log_refused(kept: &Kept) {
    if let Kept::Refused(e) = kept {
        crate::log_line!(
            "manifests: the signed detection-rule list is not used ({} {}); the built-in rules stay",
            e.code.code(),
            e.detail
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::release::tests::Key;
    use agora_protocol::release::{AGENT_LIST_NAMESPACE, RULES_LIST_NAMESPACE};

    const NOW: u64 = 1_800_000_000_000;
    const DAY: u64 = 24 * 60 * 60 * 1000;

    /// A fresh `<AGORA_HOME>` with `key` pinned as its release key, removed when dropped.
    struct Home(std::path::PathBuf);

    impl Home {
        fn new(name: &str, key: &Key) -> Home {
            let p = std::env::temp_dir()
                .join(format!("agora-rule-updates-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("release-key"), key.public_text()).unwrap();
            Home(p)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A list of one entry: the built-in `codex` manifest's own rule sections under a newer version.
    fn codex_list() -> String {
        let text = crate::manifests::BUILT_IN
            .iter()
            .find(|(n, _)| *n == "codex.toml")
            .unwrap()
            .1;
        let table: toml::Table = text.parse().unwrap();
        let mut rules = toml::Table::new();
        for k in ["detection", "anchor", "rules"] {
            if let Some(v) = table.get(k) {
                rules.insert(k.into(), v.clone());
            }
        }
        let version = table["version"].as_str().unwrap();
        serde_json::json!({
            "version": NOW - DAY,
            "expires_ms": NOW + 30 * DAY,
            "kinds": [{
                "kind": "codex",
                "manifest_version": format!("{version}.1"),
                "min_engine": 1,
                "rules_toml": toml::to_string(&rules).unwrap(),
            }],
        })
        .to_string()
    }

    fn codex_source(kept: &Kept) -> crate::manifests::Source {
        let empty = std::env::temp_dir().join("agora-rule-updates-no-folder");
        crate::manifests::load_with(&empty, kept.list())
            .0
            .into_iter()
            .find(|l| l.manifest.kind == "codex")
            .unwrap()
            .source
    }

    /// ADR-0117 Amendment A, verification: with the policy off nothing is kept (neither the list nor its record) and a list kept
    /// before is not read, so nothing is applied.
    #[test]
    fn with_the_policy_off_nothing_is_kept_or_applied() {
        let release = Key::new();
        let home = Home::new("off", &release);
        let list = codex_list();
        let sig = release.sign(RULES_LIST_NAMESPACE, list.as_bytes());
        assert_eq!(keep(false, &home.0, &list, &sig, NOW), Ok(None));
        assert!(std::fs::symlink_metadata(inst::rules_list_path(&home.0)).is_err());
        assert!(std::fs::symlink_metadata(inst::rules_list_state_path(&home.0)).is_err());
        // Kept while on, then the owner turns it off: not read.
        keep(true, &home.0, &list, &sig, NOW).unwrap().unwrap();
        assert_eq!(kept(false, &home.0, NOW), Kept::Off);
        assert_eq!(
            codex_source(&kept(false, &home.0, NOW)),
            crate::manifests::Source::BuiltIn
        );
    }

    /// With the policy on, a list signed by the pinned release key is kept and laid over the built-in kind; once it ran out, the
    /// built-in rules are in force again on the next load.
    #[test]
    fn a_kept_list_applies_until_it_runs_out() {
        let release = Key::new();
        let home = Home::new("on", &release);
        assert_eq!(kept(true, &home.0, NOW), Kept::NoList);
        let list = codex_list();
        let sig = release.sign(RULES_LIST_NAMESPACE, list.as_bytes());
        assert_eq!(
            keep(true, &home.0, &list, &sig, NOW)
                .unwrap()
                .unwrap()
                .version,
            NOW - DAY
        );
        let now = kept(true, &home.0, NOW);
        assert!(matches!(now, Kept::List(_)), "{now:?}");
        assert_eq!(codex_source(&now), crate::manifests::Source::Update);
        let later = kept(true, &home.0, NOW + 31 * DAY);
        assert!(
            matches!(&later, Kept::Refused(e) if e.detail == "expired"),
            "{later:?}"
        );
        assert_eq!(codex_source(&later), crate::manifests::Source::BuiltIn);
    }

    /// A list under another key or another namespace is never kept, and a pin file that is not a key refuses every list (never the
    /// program's own key in its place); the built-in kinds load either way.
    #[test]
    fn a_list_that_does_not_open_is_refused_and_the_built_in_kinds_stay() {
        let release = Key::new();
        let home = Home::new("refused", &release);
        let list = codex_list();
        let other = Key::new().sign(RULES_LIST_NAMESPACE, list.as_bytes());
        let crossed = release.sign(AGENT_LIST_NAMESPACE, list.as_bytes());
        for sig in [other, crossed] {
            let e = keep(true, &home.0, &list, &sig, NOW).unwrap_err();
            assert_eq!(e.detail, "signature");
        }
        assert_eq!(kept(true, &home.0, NOW), Kept::NoList);
        let sig = release.sign(RULES_LIST_NAMESPACE, list.as_bytes());
        keep(true, &home.0, &list, &sig, NOW).unwrap();
        std::fs::write(home.0.join("release-key"), "not a key\n").unwrap();
        let refused = kept(true, &home.0, NOW);
        assert!(
            matches!(&refused, Kept::Refused(e) if e.detail == "release_key"),
            "{refused:?}"
        );
        assert_eq!(codex_source(&refused), crate::manifests::Source::BuiltIn);
        assert_eq!(
            keep(true, &home.0, &list, &sig, NOW).unwrap_err().detail,
            "release_key"
        );
    }
}
