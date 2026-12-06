//! ADR-0155 slice 2 (t-2128): the bytes an owner device signs for the leader's grant (`agora-team-grant-v1`), and the grant's own rules.
//! One place for the node and the hub; the window builds the same bytes (vectors: `schema/fixtures/signing/team-grant-v1.json`). Pure:
//! no hashing, no I/O.

const DOMAIN: &[u8] = b"agora-team-grant-v1\0";

/// The actions a grant may carry (ADR-0155 decision 3, and ADR-0156 decision 10's `move_on_quota`), in the order the signed bytes list
/// them. A machine that does not know an action refuses a grant naming it.
pub const ACTIONS: [&str; 4] = ["create", "give", "move_on_quota", "take_back_stale"];

/// The actions a new grant carries unless the owner chooses others (ADR-0155 grant model, point 2).
pub const DEFAULT_ACTIONS: [&str; 2] = ["create", "give"];

/// How long a grant lasts unless the owner chooses otherwise, and the longest it may.
pub const DEFAULT_GRANT_MS: u64 = 4 * 60 * 60 * 1000;
pub const MAX_GRANT_MS: u64 = 24 * 60 * 60 * 1000;

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a grant says, as the owner signs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantText<'a> {
    pub project_id: &'a str,
    pub leader_node_id: &'a str,
    pub leader_agent_id: &'a str,
    pub first_run_id: &'a [u8],
    pub bound_run_id: &'a [u8],
    pub team_version: u64,
    pub actions: &'a [String],
    pub include_skip_permissions: bool,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub nonce: &'a str,
    pub signer_device_id: &'a str,
}

/// The signed bytes: the domain, then `F(project_id) F(leader node_id) F(leader agent_id) F(first_run hex) F(bound_run hex)
/// F(team_version) F(actions joined by ",") F("1"|"0") F(issued_at_ms) F(expires_at_ms) F(nonce) F(signer_device_id)`, the runs as 32
/// lowercase hex characters and the numbers as canonical decimals. The actions in the order the grant carries them (sorted, see
/// [`actions_ok`]).
pub fn grant_message(g: &GrantText<'_>) -> Vec<u8> {
    let mut out = DOMAIN.to_vec();
    for x in [
        g.project_id.as_bytes(),
        g.leader_node_id.as_bytes(),
        g.leader_agent_id.as_bytes(),
        hex(g.first_run_id).as_bytes(),
        hex(g.bound_run_id).as_bytes(),
        g.team_version.to_string().as_bytes(),
        g.actions.join(",").as_bytes(),
        if g.include_skip_permissions {
            b"1".as_slice()
        } else {
            b"0".as_slice()
        },
        g.issued_at_ms.to_string().as_bytes(),
        g.expires_at_ms.to_string().as_bytes(),
        g.nonce.as_bytes(),
        g.signer_device_id.as_bytes(),
    ] {
        field(&mut out, x);
    }
    out
}

/// The signed bytes of a `TeamGrant` as it is carried (its `project_id` is the folded id the writer keeps; the signature and the
/// signer's other fields are not part of the text but the signer's id is).
pub fn message_of(g: &crate::v1::TeamGrant) -> Vec<u8> {
    let leader = g.leader.clone().unwrap_or_default();
    grant_message(&GrantText {
        project_id: &g.project_id,
        leader_node_id: &leader.node_id,
        leader_agent_id: &leader.agent_id,
        first_run_id: &leader.first_run_id,
        bound_run_id: &g.bound_run_id,
        team_version: g.team_version,
        actions: &g.actions,
        include_skip_permissions: g.include_skip_permissions,
        issued_at_ms: g.issued_at_ms,
        expires_at_ms: g.expires_at_ms,
        nonce: &g.nonce,
        signer_device_id: &g.signer_device_id,
    })
}

/// A grant's actions: at least one, each one of [`ACTIONS`], sorted by their bytes and without repeats (one list, one signed text).
pub fn actions_ok(actions: &[String]) -> bool {
    !actions.is_empty()
        && actions.iter().all(|a| ACTIONS.contains(&a.as_str()))
        && actions
            .windows(2)
            .all(|w| w[0].as_bytes() < w[1].as_bytes())
}

/// A grant's time: it ends after it begins, and no later than [`MAX_GRANT_MS`] after.
pub fn lifetime_ok(issued_at_ms: u64, expires_at_ms: u64) -> bool {
    expires_at_ms > issued_at_ms && expires_at_ms - issued_at_ms <= MAX_GRANT_MS
}

/// How far a grant's signing time may be from the checking machine's clock, either way (the window of the owner's other signed actions,
/// a quota group's).
pub const ISSUE_WINDOW_MS: u64 = 15 * 60 * 1000;

/// Why a grant's shape refuses it before any signature is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantShape {
    /// Unknown, unsorted or repeated actions, or a lifetime past [`MAX_GRANT_MS`] (`protocol.invalid_message` `field` `grant`).
    Invalid,
    /// Past its expiry at `now_ms` (`team.grant_expired`).
    Expired,
    /// No signer, a nonce that is not 32 lowercase hex characters, a signature not of 64 bytes, or signed outside
    /// [`ISSUE_WINDOW_MS`] of `now_ms` (`approval.signature_invalid` `approval_id` `team_grant`).
    Signature,
}

/// t-2128 S7a: the rules a team writer (the node for its own board, the hub for a shared one) holds a grant to as it takes it, before it
/// checks the owner's signature: one place, so the two writers cannot drift.
pub fn shape(g: &crate::v1::TeamGrant, now_ms: u64) -> Result<(), GrantShape> {
    if !actions_ok(&g.actions) || !lifetime_ok(g.issued_at_ms, g.expires_at_ms) {
        return Err(GrantShape::Invalid);
    }
    if g.expires_at_ms <= now_ms {
        return Err(GrantShape::Expired);
    }
    let device = g.signer_device_id.as_str();
    if device.is_empty()
        || device.len() > 4096
        || device.contains('\0')
        || g.nonce.len() != 32
        || !g
            .nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || g.signature.len() != 64
        || g.issued_at_ms.abs_diff(now_ms) > ISSUE_WINDOW_MS
    {
        return Err(GrantShape::Signature);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// t-2128 S7a: the shape both writers hold a grant to, each rule on its own.
    #[test]
    fn a_grants_shape_is_checked_before_its_signature() {
        let now = 10 * ISSUE_WINDOW_MS;
        let good = crate::v1::TeamGrant {
            actions: words(&DEFAULT_ACTIONS),
            issued_at_ms: now,
            expires_at_ms: now + DEFAULT_GRANT_MS,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            signature: vec![1; 64],
            ..Default::default()
        };
        assert_eq!(shape(&good, now), Ok(()));
        let with = |f: &dyn Fn(&mut crate::v1::TeamGrant)| {
            let mut g = good.clone();
            f(&mut g);
            shape(&g, now)
        };
        assert_eq!(
            with(&|g| g.actions = words(&["give", "create"])),
            Err(GrantShape::Invalid)
        );
        assert_eq!(
            with(&|g| g.expires_at_ms = now + MAX_GRANT_MS + 1),
            Err(GrantShape::Invalid)
        );
        assert_eq!(
            shape(&good, now + DEFAULT_GRANT_MS),
            Err(GrantShape::Expired)
        );
        assert_eq!(
            with(&|g| g.signer_device_id.clear()),
            Err(GrantShape::Signature)
        );
        assert_eq!(
            with(&|g| g.signer_device_id = "d\u{0}1".into()),
            Err(GrantShape::Signature)
        );
        assert_eq!(
            with(&|g| g.nonce = "0123456789ABCDEF0123456789abcdef".into()),
            Err(GrantShape::Signature)
        );
        assert_eq!(
            with(&|g| {
                g.nonce.pop();
            }),
            Err(GrantShape::Signature)
        );
        assert_eq!(
            with(&|g| {
                g.signature.pop();
            }),
            Err(GrantShape::Signature)
        );
        assert_eq!(
            with(&|g| g.issued_at_ms = now - ISSUE_WINDOW_MS - 1),
            Err(GrantShape::Signature)
        );
        assert_eq!(with(&|g| g.issued_at_ms = now + ISSUE_WINDOW_MS), Ok(()));
    }

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_grants_actions_are_known_sorted_and_unique() {
        assert!(actions_ok(&words(&DEFAULT_ACTIONS)));
        assert!(actions_ok(&words(&ACTIONS)));
        assert!(actions_ok(&words(&["give"])));
        for bad in [
            &[][..],
            &["give", "create"],
            &["give", "give"],
            &["approve"],
            &["Give"],
        ] {
            assert!(!actions_ok(&words(bad)), "{bad:?}");
        }
    }

    #[test]
    fn a_grant_lasts_at_most_a_day() {
        assert!(lifetime_ok(10, 10 + DEFAULT_GRANT_MS));
        assert!(lifetime_ok(10, 10 + MAX_GRANT_MS));
        assert!(!lifetime_ok(10, 11 + MAX_GRANT_MS));
        assert!(!lifetime_ok(10, 10));
        assert!(!lifetime_ok(10, 9));
    }
}
