//! ADR-0156 slice 1 (t-2154): the bytes an owner device signs for a quota group or a project's quota settings (`agora-quota-share-v1`,
//! implementation note 1). One place for the node and the hub; the window builds the same bytes (vectors:
//! `schema/fixtures/signing/quota-share-v1.json`). Pure: no hashing, no I/O.

const DOMAIN: &[u8] = b"agora-quota-share-v1\0";

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

fn signed(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = DOMAIN.to_vec();
    for x in parts {
        field(&mut out, x);
    }
    out
}

/// The signed bytes of a `QuotaGroupSet` sent to `node_id`: the domain, then `F("group-set") F(node_id) F(kind) F(account) F(group)
/// F(signed_at_ms) F(nonce)`, the time as a canonical decimal. `account` is empty for the default login.
pub fn group_set_message(
    node_id: &str,
    kind: &str,
    account: &str,
    group: &str,
    signed_at_ms: u64,
    nonce: &str,
) -> Vec<u8> {
    signed(&[
        b"group-set",
        node_id.as_bytes(),
        kind.as_bytes(),
        account.as_bytes(),
        group.as_bytes(),
        signed_at_ms.to_string().as_bytes(),
        nonce.as_bytes(),
    ])
}

/// The signed bytes of a `QuotaGroupClear` sent to `node_id`: the domain, then `F("group-clear") F(node_id) F(kind) F(account)
/// F(signed_at_ms) F(nonce)`.
pub fn group_clear_message(
    node_id: &str,
    kind: &str,
    account: &str,
    signed_at_ms: u64,
    nonce: &str,
) -> Vec<u8> {
    signed(&[
        b"group-clear",
        node_id.as_bytes(),
        kind.as_bytes(),
        account.as_bytes(),
        signed_at_ms.to_string().as_bytes(),
        nonce.as_bytes(),
    ])
}

/// The signed bytes of a `ProjectQuotaSettingsSet`: the domain, then `F("project") F(project_id) F(share) F(n) F(route_1) … F(route_n)
/// F(signed_at_ms) F(nonce)`, `share` as `true` or `false`, `n` the number of routes as a canonical decimal, the routes in the order
/// the message carries them (sorted, without repeats, or the hub refuses the setting).
pub fn project_message(
    project_id: &str,
    share: bool,
    routes: &[String],
    signed_at_ms: u64,
    nonce: &str,
) -> Vec<u8> {
    let share = if share { "true" } else { "false" };
    let count = routes.len().to_string();
    let at = signed_at_ms.to_string();
    let mut parts: Vec<&[u8]> = vec![
        b"project",
        project_id.as_bytes(),
        share.as_bytes(),
        count.as_bytes(),
    ];
    parts.extend(routes.iter().map(|r| r.as_bytes()));
    parts.push(at.as_bytes());
    parts.push(nonce.as_bytes());
    signed(&parts)
}

/// A group name (and a route that names a group): 1 to 64 of `[a-z0-9-]`, the share name rule, so an email or a display name cannot be
/// one.
pub fn is_group_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text moved between neighbouring fields, or a set sent as a clear, signs different bytes.
    #[test]
    fn each_field_and_action_is_bound() {
        let a = group_set_message("b", "claude-code", "", "team-max", 5, "n");
        let b = group_set_message("b", "claude-code", "team-max", "", 5, "n");
        let c = group_clear_message("b", "claude-code", "", 5, "n");
        let d = group_set_message("c", "claude-code", "", "team-max", 5, "n");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        let r = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let p = project_message("p", true, &r(&["a", "bc"]), 5, "n");
        assert_ne!(p, project_message("p", true, &r(&["ab", "c"]), 5, "n"));
        assert_ne!(p, project_message("p", false, &r(&["a", "bc"]), 5, "n"));
        assert_ne!(
            project_message("p", true, &r(&[]), 15, "n"),
            project_message("p", true, &r(&["1"]), 5, "n")
        );
    }

    #[test]
    fn a_group_name_cannot_hold_an_email_or_a_display_name() {
        for ok in ["team-max", "solo", "a", "0-9", &"a".repeat(64)] {
            assert!(is_group_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Team",
            "me@example.org",
            "two words",
            "dot.name",
            "under_score",
            "ç",
            &"a".repeat(65),
        ] {
            assert!(!is_group_name(bad), "{bad}");
        }
    }
}
