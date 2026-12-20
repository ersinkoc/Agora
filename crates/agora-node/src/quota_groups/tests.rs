//! ADR-0156 slice 1 (t-2154): the node takes a quota group only as one of its owner devices signed it for this node, and the newest
//! word for a (kind, account) wins, across a restart.

use super::*;
use crate::approvals::{NodeApprovals, Verifier};
use crate::grants::{Grants, SignedCommands};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

/// The approvals' own verifier is not what a quota group is checked with (the owner-marked trust file is), so it refuses everything.
struct Nobody;
impl Verifier for Nobody {
    fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
        false
    }
}

const NOW: u64 = 1_796_480_000_000;

struct Owner {
    dir: std::path::PathBuf,
    key: EcdsaKeyPair,
    rng: SystemRandom,
    nonce: std::cell::Cell<u32>,
}

impl Owner {
    /// A fresh data folder whose trust file holds `dev-1` (an owner device when `owner`).
    fn new(name: &str, owner: bool) -> Self {
        let rng = SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-quota-groups-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        crate::device_trust::confirm(&file, "dev-1", key.public_key().as_ref(), owner).unwrap();
        Self {
            dir,
            key,
            rng,
            nonce: std::cell::Cell::new(0),
        }
    }

    fn grants(&self, limited: bool) -> Arc<Grants> {
        let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(Nobody)));
        let mut g = Grants::new("node-a", approvals, SignedCommands::default())
            .with_owner_file(self.dir.join(crate::approvals::TRUSTED_DEVICES_FILE))
            .with_directory_nonce_file(self.dir.join("directory-nonces.json"));
        if limited {
            g = g.with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [("dev-1".to_string(), ["p".to_string()].into())].into(),
            )));
        }
        Arc::new(g)
    }

    fn store(&self) -> QuotaGroups {
        QuotaGroups::open(&self.dir, self.grants(false))
    }

    fn next_nonce(&self) -> String {
        self.nonce.set(self.nonce.get() + 1);
        format!("{:032x}", self.nonce.get())
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key.sign(&self.rng, message).unwrap().as_ref().to_vec()
    }

    /// A set signed for `node` at `at`.
    fn set(&self, node: &str, account: &str, group: &str, at: u64) -> v1::QuotaGroupSet {
        let nonce = self.next_nonce();
        let msg = agora_protocol::quota_share::group_set_message(
            node,
            "claude-code",
            account,
            group,
            at,
            &nonce,
        );
        v1::QuotaGroupSet {
            kind: "claude-code".into(),
            account: account.into(),
            group: group.into(),
            signed_at_ms: at,
            nonce,
            signer_device_id: "dev-1".into(),
            signature: self.sign(&msg),
        }
    }

    fn clear(&self, account: &str, at: u64) -> v1::QuotaGroupClear {
        let nonce = self.next_nonce();
        let msg = agora_protocol::quota_share::group_clear_message(
            "node-a",
            "claude-code",
            account,
            at,
            &nonce,
        );
        v1::QuotaGroupClear {
            kind: "claude-code".into(),
            account: account.into(),
            signed_at_ms: at,
            nonce,
            signer_device_id: "dev-1".into(),
            signature: self.sign(&msg),
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_owner_device_sets_and_clears_a_group_and_the_newest_word_wins_across_a_restart() {
    let o = Owner::new("owner", true);
    let s = o.store();
    assert_eq!(
        s.set(&o.set("node-a", "", "team-max", NOW), NOW),
        Ok(Applied::Changed)
    );
    assert_eq!(
        s.set(&o.set("node-a", "acct-2", "solo-b", NOW), NOW),
        Ok(Applied::Changed)
    );
    assert_eq!(
        s.group_of("claude-code", ""),
        Some(("team-max".into(), NOW))
    );
    assert_eq!(
        s.group_of("claude-code", "acct-2"),
        Some(("solo-b".into(), NOW))
    );
    assert_eq!(s.group_of("codex", ""), None, "another kind has no group");

    // A newer word replaces it; an older one, or another word signed at the same moment, is refused and changes nothing.
    assert_eq!(
        s.set(&o.set("node-a", "", "solo", NOW + 5), NOW),
        Ok(Applied::Changed)
    );
    let stale = Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "signed_at_ms");
    assert_eq!(
        s.set(&o.set("node-a", "", "team-max", NOW + 1), NOW),
        Err(stale.clone())
    );
    assert_eq!(
        s.set(&o.set("node-a", "", "other", NOW + 5), NOW),
        Err(stale.clone())
    );
    assert_eq!(
        s.group_of("claude-code", ""),
        Some(("solo".into(), NOW + 5))
    );

    // A clear is the newest word: the older set cannot come back, and a restart reads it back.
    assert_eq!(s.clear(&o.clear("", NOW + 10), NOW), Ok(Applied::Changed));
    assert_eq!(s.group_of("claude-code", ""), None);
    assert_eq!(
        s.set(&o.set("node-a", "", "solo", NOW + 6), NOW),
        Err(stale)
    );
    let again = o.store();
    assert_eq!(again.group_of("claude-code", ""), None);
    assert_eq!(
        again.group_of("claude-code", "acct-2"),
        Some(("solo-b".into(), NOW))
    );
    assert_eq!(
        again.set(&o.set("node-a", "", "team-max", NOW + 11), NOW),
        Ok(Applied::Changed)
    );
    assert_eq!(
        again.group_of("claude-code", ""),
        Some(("team-max".into(), NOW + 11))
    );
}

#[test]
fn a_word_signed_for_another_machine_or_by_a_device_that_is_not_the_owners_is_refused() {
    let o = Owner::new("refused", true);
    let s = o.store();
    let bad = Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "quota_group");
    // Signed for machine B, sent to this one (node-a): the hub cannot replay it here.
    assert_eq!(
        s.set(&o.set("node-b", "", "team-max", NOW), NOW),
        Err(bad.clone())
    );
    // A forged signature, a reused nonce, and a time outside 15 minutes either way.
    let mut forged = o.set("node-a", "", "team-max", NOW);
    forged.signature[0] ^= 1;
    assert_eq!(s.set(&forged, NOW), Err(bad.clone()));
    let first = o.set("node-a", "", "team-max", NOW);
    assert_eq!(s.set(&first, NOW), Ok(Applied::Changed));
    let mut replay = first.clone();
    replay.signed_at_ms = NOW; // the same signature and nonce again
    assert_eq!(
        s.set(&replay, NOW),
        Err(bad.clone()),
        "a nonce is spent once"
    );
    assert_eq!(
        s.set(&o.set("node-a", "", "solo", NOW - 16 * 60_000), NOW),
        Err(bad.clone())
    );
    assert_eq!(
        s.set(&o.set("node-a", "", "solo", NOW + 16 * 60_000), NOW),
        Err(bad)
    );
    // A group that could hold an email, a kind that is not a kind.
    let mut email = o.set("node-a", "", "me@example.org", NOW + 1);
    email.group = "me@example.org".into();
    assert_eq!(
        s.set(&email, NOW),
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "group"))
    );
    assert_eq!(
        s.group_of("claude-code", ""),
        Some(("team-max".into(), NOW))
    );

    // A trusted device that is not marked as the owner's, and an owner device the owner limited to some projects.
    let not_owner = Owner::new("not-owner", false);
    let forbidden = Error::new(ErrorCode::AuthForbidden).with("action", "quota_group");
    assert_eq!(
        not_owner
            .store()
            .set(&not_owner.set("node-a", "", "team-max", NOW), NOW),
        Err(forbidden.clone())
    );
    let limited = Owner::new("limited", true);
    let ls = QuotaGroups::open(&limited.dir, limited.grants(true));
    assert_eq!(
        ls.set(&limited.set("node-a", "", "team-max", NOW), NOW),
        Err(forbidden)
    );
    assert_eq!(ls.group_of("claude-code", ""), None);
}

#[test]
fn an_unreadable_file_is_no_group_never_a_guess() {
    let o = Owner::new("unreadable", true);
    std::fs::write(o.dir.join(FILE), b"{ not json").unwrap();
    let s = o.store();
    assert_eq!(s.group_of("claude-code", ""), None);
    // The owner signs again, and the file is written whole.
    assert_eq!(
        s.set(&o.set("node-a", "", "team-max", NOW), NOW),
        Ok(Applied::Changed)
    );
    assert_eq!(
        o.store().group_of("claude-code", ""),
        Some(("team-max".into(), NOW))
    );
}

/// agent-113's review: when the store is full, a word for a new pair drops the clears older than the signature window (no older set
/// can pass it any more); with only groups in force, or clears still inside the window, it is refused.
#[test]
fn a_full_store_frees_old_clears_and_nothing_else() {
    let o = Owner::new("full", true);
    let s = o.store();
    let old = NOW - crate::grants::QUOTA_GROUP_WINDOW_MS - 1;
    let entry = |account: String, group: Option<&str>, at: u64| Entry {
        kind: "claude-code".into(),
        account,
        group: group.map(str::to_string),
        signed_at_ms: at,
    };
    for i in 0..MAX_ENTRIES - 1 {
        assert_eq!(
            s.apply(entry(format!("a{i}"), Some("g"), old), NOW),
            Ok(Applied::Changed)
        );
    }
    // One clear still inside the window: full, and nothing may go.
    assert_eq!(
        s.apply(entry("recent".into(), None, NOW - 1), NOW),
        Ok(Applied::Changed)
    );
    let full = Error::new(ErrorCode::NodeResourceLimit)
        .with("resource", "quota_groups")
        .with("limit", i64::try_from(MAX_ENTRIES).unwrap());
    assert_eq!(
        s.apply(entry("new".into(), Some("g"), NOW), NOW),
        Err(full.clone())
    );
    // The clear ages past the window: the next new pair takes its place, and every group in force stays.
    let later = NOW + crate::grants::QUOTA_GROUP_WINDOW_MS + 1;
    assert_eq!(
        s.apply(entry("new".into(), Some("g"), later), later),
        Ok(Applied::Changed)
    );
    assert_eq!(s.group_of("claude-code", "new"), Some(("g".into(), later)));
    assert_eq!(s.group_of("claude-code", "a0"), Some(("g".into(), old)));
    assert_eq!(
        s.apply(entry("another".into(), Some("g"), later), later),
        Err(full)
    );
}

/// t-11955: a set an owner device signed, on a machine that cannot read its revocations file whole, is refused naming the file
/// (`device.trust_file_unreadable`, the machine and the file's name), not as a bad signature; a set whose signature does not verify
/// is refused as before and says nothing of the file (agent-249's M1). Nothing is taken either way.
#[test]
fn a_set_on_a_machine_that_cannot_read_its_revocations_names_the_file_only_for_a_good_signature() {
    let o = Owner::new("unreadable-revocations", true);
    let s = o.store();
    std::fs::write(
        o.dir.join(crate::device_trust::REVOCATIONS_FILE),
        b"dev-gone 1\n\xff\xfe\n",
    )
    .unwrap();
    assert_eq!(
        s.set(&o.set("node-a", "", "team-max", NOW), NOW),
        Err(Error::new(ErrorCode::DeviceTrustFileUnreadable)
            .with("node_id", "node-a")
            .with("file", crate::device_trust::REVOCATIONS_FILE))
    );
    let mut bad = o.set("node-a", "", "team-max", NOW + 1);
    bad.signature[5] ^= 1;
    assert_eq!(
        s.set(&bad, NOW).map_err(|e| e.code),
        Err(ErrorCode::ApprovalSignatureInvalid)
    );
    assert_eq!(s.group_of("claude-code", ""), None, "nothing was taken");
}
