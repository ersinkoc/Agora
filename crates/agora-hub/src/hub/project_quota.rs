//! ADR-0156 slice 1 (t-2809): the owner's quota settings of a project, kept by the hub. The command is the unscoped owner's (the
//! dispatch gate); the settings are signed by one of the owner's devices that is not revoked, under `agora-quota-share-v1` over the
//! project id exactly as the device sent it (`agora_protocol::quota_share::project_message`), within 15 minutes of the hub's clock,
//! and newer than the ones in force for the project (its folded id, ADR-0115, so two spellings of one project are one setting); so
//! neither a replay nor an older word replaces them. Residual: an owner word dated up to 15 minutes ahead holds back any newer word
//! until then (owner-signed, so the owner's own doing).

use super::*;
use agora_protocol::v1::{ProjectQuotaSettings, ProjectQuotaSettingsSet};
use agora_protocol::{Error, ErrorCode};

/// How far a signature's `signed_at_ms` may be from the hub's clock, as a machine allows for a quota group.
const SIGNED_WINDOW_MS: u64 = 15 * 60 * 1000;
/// Longest project id a setting names.
const MAX_PROJECT_BYTES: usize = 256;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// The project id as the settings key it: folded (ADR-0115); `None` for one no project has.
fn project_of(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= MAX_PROJECT_BYTES && !id.chars().any(char::is_control))
        .then(|| agora_core::fold_project_id(id).into_owned())
}

impl Hub {
    /// The settings in force for a project (folded): `share` off and no routes when none were set.
    pub(crate) fn project_quota_get(
        &self,
        project_id: &str,
    ) -> Result<ProjectQuotaSettings, Error> {
        let project = project_of(project_id).ok_or_else(|| invalid("project_id"))?;
        crate::project_quota::settings(self.store(), &project)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "project_quota.get"))
    }

    /// Checks and keeps the owner's signed settings of a project, and answers the settings now in force. Refused: a project id no
    /// project has (`project_id`), routes that are not sorted names without repeats (`routes`), a signature that does not verify against
    /// an owner device that is not revoked or that is not within 15 minutes of the hub's clock (`approval.signature_invalid`), and
    /// settings no newer than the ones in force (`signed_at_ms`). Checked and kept under the hub lock, so two settings are never kept
    /// out of order.
    pub(crate) fn project_quota_set(
        &self,
        set: &ProjectQuotaSettingsSet,
        now_ms: u64,
    ) -> Result<ProjectQuotaSettings, Error> {
        let project = project_of(&set.project_id).ok_or_else(|| invalid("project_id"))?;
        if !agora_protocol::quota_share::routes_ok(&set.routes) {
            return Err(invalid("routes"));
        }
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "quota_project");
        if set.signer_device_id.is_empty()
            || set.signer_device_id.len() > 4096
            || set.nonce.len() != 32
            || !set.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || set.signature.len() != 64
            || set.signed_at_ms.abs_diff(now_ms) > SIGNED_WINDOW_MS
        {
            return Err(bad());
        }
        // Over the id as the device signed it (agent-113's review): a device that signs the spelling the window shows is never refused;
        // the setting is still kept under the folded id.
        let message = agora_protocol::quota_share::project_message(
            &set.project_id,
            set.share,
            &set.routes,
            set.signed_at_ms,
            &set.nonce,
        );
        let key = self
            .owner_device_key(&set.signer_device_id)
            .ok_or_else(bad)?;
        if !crate::devices::verifies(&key, &message, &set.signature) {
            return Err(bad());
        }
        let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "project_quota.set");
        let _g = self.lock();
        let held = crate::project_quota::settings(self.store(), &project).map_err(internal)?;
        if set.signed_at_ms <= held.signed_at_ms {
            return Err(invalid("signed_at_ms"));
        }
        let kept = ProjectQuotaSettings {
            project_id: project,
            share: set.share,
            routes: set.routes.clone(),
            signed_at_ms: set.signed_at_ms,
            signer_device_id: set.signer_device_id.clone(),
        };
        crate::project_quota::save(self.store(), &kept).map_err(internal)?;
        Ok(kept)
    }

    /// ADR-0156 slice 2 (t-2870): records the owner's group word `node` took (it answered the command ok), under the hub lock as the
    /// machine keeps it ([`crate::quota_words`]). A word the store could not keep is written to the log: until the owner sends it again,
    /// readings of a group it set do not count, and readings of the group it ended age out within the hour (note 6).
    pub(crate) fn quota_word_taken(&self, node: &str, word: crate::quota_words::Word, now_ms: u64) {
        let _g = self.lock();
        if let Err(e) = crate::quota_words::record(self.store(), node, word, now_ms) {
            crate::log_line!("quota group word for {node} not kept: {e}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::devices::tests::Key;

    const NOW: u64 = 1_800_000_000_000;

    /// A hub whose owner has one device, `owner_key`'s, and a revoked one.
    fn hub_with_owner_device() -> (Hub, Key, Key) {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let devices = crate::devices::Devices::new(hub.store());
        let owner = Key::new();
        devices
            .register("owner", &owner.register("web-owner", "Owner", NOW), NOW)
            .unwrap();
        let revoked = Key::new();
        devices
            .register("owner", &revoked.register("web-old", "Old", NOW), NOW)
            .unwrap();
        devices
            .record_revocation("owner", &owner.revoke("web-owner", "web-old", NOW), NOW)
            .unwrap();
        (hub, owner, revoked)
    }

    fn signed(
        key: &Key,
        device: &str,
        project: &str,
        share: bool,
        routes: &[&str],
        at: u64,
    ) -> ProjectQuotaSettingsSet {
        let routes: Vec<String> = routes.iter().map(|r| (*r).to_string()).collect();
        let nonce = format!("{at:032x}");
        let message =
            agora_protocol::quota_share::project_message(project, share, &routes, at, &nonce);
        ProjectQuotaSettingsSet {
            project_id: project.into(),
            share,
            routes,
            signed_at_ms: at,
            nonce,
            signer_device_id: device.into(),
            signature: key.sign(&message),
        }
    }

    #[test]
    fn the_owners_signed_settings_are_kept_and_a_replay_or_older_word_is_refused() {
        let (hub, owner, _) = hub_with_owner_device();
        let p = "github.com/acme/app#a1b2";
        assert!(!hub.project_quota_get(p).unwrap().share);
        let first = signed(
            &owner,
            "web-owner",
            p,
            true,
            &["laptop/claude-code", "team-max"],
            NOW,
        );
        let kept = hub.project_quota_set(&first, NOW).unwrap();
        assert_eq!(
            (
                kept.share,
                kept.routes.len(),
                kept.signed_at_ms,
                kept.signer_device_id.as_str()
            ),
            (true, 2, NOW, "web-owner")
        );
        assert_eq!(hub.project_quota_get(p).unwrap(), kept);
        // The same signature again, and an older one, change nothing.
        for again in [
            first.clone(),
            signed(&owner, "web-owner", p, false, &[], NOW - 1),
        ] {
            let e = hub.project_quota_set(&again, NOW + 5).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
        }
        assert_eq!(hub.project_quota_get(p).unwrap(), kept);
        // A newer word turns it off.
        let off = signed(&owner, "web-owner", p, false, &[], NOW + 10);
        assert!(!hub.project_quota_set(&off, NOW + 10).unwrap().share);
    }

    #[test]
    fn only_an_owner_device_signing_these_very_settings_is_taken() {
        let (hub, owner, revoked) = hub_with_owner_device();
        let p = "github.com/acme/app#a1b2";
        let stranger = Key::new();
        let sig = |e: Error| assert_eq!(e.code, ErrorCode::ApprovalSignatureInvalid);
        // A revoked device, a device the hub does not know as the owner's, a wrong device id.
        sig(hub
            .project_quota_set(&signed(&revoked, "web-old", p, true, &[], NOW), NOW)
            .unwrap_err());
        sig(hub
            .project_quota_set(&signed(&stranger, "web-x", p, true, &[], NOW), NOW)
            .unwrap_err());
        sig(hub
            .project_quota_set(&signed(&stranger, "web-owner", p, true, &[], NOW), NOW)
            .unwrap_err());
        // Settings other than the signed ones: another project, share flipped, a route added.
        let mut other = signed(&owner, "web-owner", p, true, &[], NOW);
        other.project_id = "github.com/acme/other".into();
        sig(hub.project_quota_set(&other, NOW).unwrap_err());
        let mut flipped = signed(&owner, "web-owner", p, false, &[], NOW);
        flipped.share = true;
        sig(hub.project_quota_set(&flipped, NOW).unwrap_err());
        let mut more = signed(&owner, "web-owner", p, true, &["a"], NOW);
        more.routes = vec!["a".into(), "b".into()];
        sig(hub.project_quota_set(&more, NOW).unwrap_err());
        // Out of the clock window either way.
        sig(hub
            .project_quota_set(
                &signed(
                    &owner,
                    "web-owner",
                    p,
                    true,
                    &[],
                    NOW - SIGNED_WINDOW_MS - 1,
                ),
                NOW,
            )
            .unwrap_err());
        sig(hub
            .project_quota_set(
                &signed(
                    &owner,
                    "web-owner",
                    p,
                    true,
                    &[],
                    NOW + SIGNED_WINDOW_MS + 1,
                ),
                NOW,
            )
            .unwrap_err());
        assert!(!hub.project_quota_get(p).unwrap().share, "nothing kept");
    }

    #[test]
    fn the_project_is_folded_and_malformed_settings_are_refused_before_the_signature() {
        let (hub, owner, _) = hub_with_owner_device();
        // Signed over the spelling the device shows: verified as sent, kept under the folded id, read back under any spelling.
        let set = signed(
            &owner,
            "web-owner",
            "github.com/Acme/App#a1b2",
            true,
            &[],
            NOW,
        );
        assert_eq!(
            hub.project_quota_set(&set, NOW).unwrap().project_id,
            "github.com/acme/app#a1b2"
        );
        assert!(
            hub.project_quota_get("github.com/ACME/app#a1b2")
                .unwrap()
                .share
        );
        // Signed over one spelling, sent with another: not what the device signed.
        let mut other = signed(
            &owner,
            "web-owner",
            "github.com/acme/app#a1b2",
            false,
            &[],
            NOW + 1,
        );
        other.project_id = "github.com/Acme/App#a1b2".into();
        assert_eq!(
            hub.project_quota_set(&other, NOW).unwrap_err().code,
            ErrorCode::ApprovalSignatureInvalid
        );
        // A word in either spelling is one setting: an older one under the other spelling is refused.
        let older = signed(
            &owner,
            "web-owner",
            "github.com/acme/app#a1b2",
            false,
            &[],
            NOW - 1,
        );
        assert_eq!(
            hub.project_quota_set(&older, NOW).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        let field = |e: Error, f: &str| {
            assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
            assert_eq!(e.params.get("field"), Some(&f.into()));
        };
        for bad in [String::new(), "p".repeat(257), "a\nb".into()] {
            field(
                hub.project_quota_set(&signed(&owner, "web-owner", &bad, true, &[], NOW + 1), NOW)
                    .unwrap_err(),
                "project_id",
            );
            field(hub.project_quota_get(&bad).unwrap_err(), "project_id");
        }
        for routes in [vec!["b", "a"], vec!["a", "a"], vec!["Bad Name"]] {
            let set = signed(&owner, "web-owner", "p", true, &routes, NOW + 1);
            field(hub.project_quota_set(&set, NOW).unwrap_err(), "routes");
        }
    }
}
