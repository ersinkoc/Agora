//! ADR-0156 slice 1 (t-2809): a project's quota settings as the hub keeps them: `quota.share` and the routes its work may use
//! (`quota.routes`), with when and by which owner device they were signed. One settings row per project, the encoded
//! `ProjectQuotaSettings`; they reach a standby with the settings table and move with an export. Never sent to a machine: a machine's
//! guard is its own `quota.share_to_projects`.

use prost::Message;

use agora_protocol::v1;

use crate::store::{EventStore, SqliteStore, StoreError};

const SETTINGS_PREFIX: &str = "quota.project.";

fn key(project: &str) -> String {
    format!("{SETTINGS_PREFIX}{project}")
}

/// The settings in force for `project` (folded); `share` off, no routes and no signature when none were set, or the row does not read.
pub(crate) fn settings(
    store: &SqliteStore,
    project: &str,
) -> Result<v1::ProjectQuotaSettings, StoreError> {
    // ADR-0189: a setting saved before the project's repository moved is read under its new id.
    let saved = crate::store::project_setting(store, SETTINGS_PREFIX, project)?
        .and_then(|b| v1::ProjectQuotaSettings::decode(b.as_slice()).ok())
        .unwrap_or_default();
    Ok(v1::ProjectQuotaSettings {
        project_id: project.to_string(),
        ..saved
    })
}

/// Keeps `settings` as the ones in force for their project.
pub(crate) fn save(
    store: &SqliteStore,
    settings: &v1::ProjectQuotaSettings,
) -> Result<(), StoreError> {
    store.set_setting(&key(&settings.project_id), &settings.encode_to_vec())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// ADR-0189: settings saved before the project's repository moved are read under its new id; the old record is not rewritten.
    #[test]
    fn settings_saved_under_a_moved_projects_old_id_read_back_under_its_new_one() {
        let store = SqliteStore::open_in_memory().unwrap();
        let kept = v1::ProjectQuotaSettings {
            project_id: "github.com/ersinkoc/agora#0123456789abcdef0123456789abcdef01234567".into(),
            share: true,
            ..Default::default()
        };
        store
            .set_setting(
                &key("github.com/ersinkoc/agora#0123456789abcdef0123456789abcdef01234567"),
                &kept.encode_to_vec(),
            )
            .unwrap();
        let read = settings(
            &store,
            "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567",
        )
        .unwrap();
        assert!(read.share);
        assert_eq!(
            read.project_id,
            "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567"
        );
        assert!(
            store
                .setting(&key(
                    "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567"
                ))
                .unwrap()
                .is_none(),
            "read, not rewritten"
        );
        // A2: once the new id has its own, it wins; the old record is never merged in.
        let new = "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567";
        save(
            &store,
            &v1::ProjectQuotaSettings {
                project_id: new.into(),
                share: false,
                routes: vec!["solo".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let read = settings(&store, new).unwrap();
        assert!(!read.share);
        assert_eq!(read.routes, ["solo"]);
    }

    #[test]
    fn a_project_without_settings_shares_nothing_and_a_saved_one_reads_back() {
        let store = SqliteStore::open_in_memory().unwrap();
        let none = settings(&store, "github.com/acme/app").unwrap();
        assert_eq!(
            none,
            v1::ProjectQuotaSettings {
                project_id: "github.com/acme/app".into(),
                ..Default::default()
            }
        );
        let kept = v1::ProjectQuotaSettings {
            project_id: "github.com/acme/app".into(),
            share: true,
            routes: vec!["laptop/claude-code".into(), "team-max".into()],
            signed_at_ms: 1_700_000_000_000,
            signer_device_id: "web-1".into(),
        };
        save(&store, &kept).unwrap();
        assert_eq!(settings(&store, "github.com/acme/app").unwrap(), kept);
        // Another project, and one whose id begins like it, are untouched.
        assert!(!settings(&store, "github.com/acme/app2").unwrap().share);
        // A row that does not read is no setting, never a share.
        store
            .set_setting("quota.project.broken", b"\xff\xff")
            .unwrap();
        assert!(!settings(&store, "broken").unwrap().share);
    }
}
