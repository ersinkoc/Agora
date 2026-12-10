//! ADR-0166: the bytes of an agent self-update's plan (`agent-self-update-action-v1`, hashed by the caller with SHA-256) and of the
//! owner's signed word on it (`agent-self-update-v1`). One place for the node; the web window builds the same bytes (vectors:
//! `schema/fixtures/signing/agent-self-update-v1.json`). Pure: no hashing, no I/O.
//!
//! The plan binds what ADR-0166 item 3 names: the machine, the kind, whether it only checks, the resolved program, the exact argv the
//! node's own manifest gives, the version before, and whether it may run while agents of the kind run. The nonce and expiry are in the
//! signed bytes.

/// `F(x)`: the decimal byte length of `x`, `:`, then `x` (the same framing as `agent_install`).
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

fn flag(b: bool) -> &'static [u8] {
    if b {
        b"1"
    } else {
        b"0"
    }
}

/// What a self-update would run, as the node planned it from its own manifest (`AgentSelfUpdatePlanResult` fields 1 to 7).
#[derive(Debug, Clone, Copy)]
pub struct Action<'a> {
    pub node_id: &'a str,
    pub kind: &'a str,
    pub check: bool,
    pub executable: &'a str,
    pub argv: &'a [String],
    pub from_version: &'a str,
    pub allow_while_running: bool,
}

/// The bytes the plan's hash is taken over: `agent-self-update-action-v1`, one NUL byte, then `F(node_id) F(kind) F(check)
/// F(executable) F(count) F(arg)… F(from_version) F(allow_while_running)`, each bool as `1` or `0`, the count as a canonical decimal.
pub fn action_bytes(a: &Action<'_>) -> Vec<u8> {
    let mut out = b"agent-self-update-action-v1\0".to_vec();
    field(&mut out, a.node_id.as_bytes());
    field(&mut out, a.kind.as_bytes());
    field(&mut out, flag(a.check));
    field(&mut out, a.executable.as_bytes());
    field(&mut out, a.argv.len().to_string().as_bytes());
    for arg in a.argv {
        field(&mut out, arg.as_bytes());
    }
    field(&mut out, a.from_version.as_bytes());
    field(&mut out, flag(a.allow_while_running));
    out
}

/// The signed bytes of an `AgentSelfUpdate`: `agent-self-update-v1`, one NUL byte, then `F(node_id) F(kind) F(check)
/// F(hex(action_hash)) F(nonce) F(expires_at_ms)`, the hash in lowercase hex.
pub fn signed_message(
    node_id: &str,
    kind: &str,
    check: bool,
    action_hash: &[u8],
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let hash: String = action_hash.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = b"agent-self-update-v1\0".to_vec();
    field(&mut out, node_id.as_bytes());
    field(&mut out, kind.as_bytes());
    field(&mut out, flag(check));
    for x in [hash.as_str(), nonce, &expires_at_ms.to_string()] {
        field(&mut out, x.as_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_domains_differ_from_the_installs() {
        let argv = ["claude".to_string(), "update".to_string()];
        let a = Action {
            node_id: "n",
            kind: "claude-code",
            check: false,
            executable: "/usr/bin/claude",
            argv: &argv,
            from_version: "2.1.341",
            allow_while_running: false,
        };
        assert!(action_bytes(&a).starts_with(b"agent-self-update-action-v1\0"));
        assert!(
            signed_message("n", "k", true, &[0xab], "x", 1).starts_with(b"agent-self-update-v1\0")
        );
    }

    #[test]
    fn an_argument_cannot_be_moved_across_a_field() {
        let one = ["a b".to_string()];
        let two = ["a".to_string(), "b".to_string()];
        let base = Action {
            node_id: "n",
            kind: "k",
            check: false,
            executable: "e",
            argv: &one,
            from_version: "1",
            allow_while_running: false,
        };
        let other = Action { argv: &two, ..base };
        assert_ne!(action_bytes(&base), action_bytes(&other));
        let run = Action {
            allow_while_running: true,
            ..base
        };
        assert_ne!(action_bytes(&base), action_bytes(&run));
    }
}
