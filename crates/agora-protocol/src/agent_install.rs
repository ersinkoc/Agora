//! ADR-0142: the bytes of an agent install's plan (`agent-install-action-v1`, hashed by the caller with SHA-256) and of the person's signed
//! word on it (`agent-install-v1`). One place for the node; the web window builds the same bytes (vectors:
//! `schema/fixtures/signing/agent-install-v1.json`). ADR-0142 Amendment C: an `archive-tree` plan's bytes are `agent-install-action-v2`
//! (`schema/fixtures/signing/agent-install-v2.json`). Pure: no hashing, no I/O.

use crate::signing::field;
use crate::v1::AgentInstallAction;

/// ADR-0142 Amendment C: the installer kind that writes a folder of files.
pub const ARCHIVE_TREE: &str = "archive-tree";

/// ADR-0142 Amendment C (agent-224): whether an action's tree fields agree with its installer. Since `installer` chooses the domain,
/// v1's bytes do not cover `archive_root` or `files`: an action that is not `archive-tree` must carry neither, and an `archive-tree` one
/// must list at least one file. A node refuses an action that fails this, so unsigned tree fields never ride a signed plan.
pub fn tree_fields_agree(a: &AgentInstallAction) -> bool {
    if a.installer == ARCHIVE_TREE {
        !a.files.is_empty()
    } else {
        a.archive_root.is_empty() && a.files.is_empty()
    }
}

/// The bytes the plan's hash is taken over: `agent-install-action-v1`, one NUL byte, then every field of [`AgentInstallAction`] up to
/// `verify_args` (18) in field-number order as `F(x)`: an enum by its number, `list_version` as a canonical decimal, `verify_args` as
/// `F(count)` then each `F(arg)`. ADR-0142 Amendment C: an `archive-tree` plan's bytes are `agent-install-action-v2`, one NUL byte, the
/// same fields, then `F(archive_root)`, `F(count of files)` and, per file, `F(path)` `F(exec as 0 or 1)`; every other plan keeps v1 byte
/// for byte (and never carries a tree).
pub fn action_bytes(a: &AgentInstallAction) -> Vec<u8> {
    let tree = a.installer == ARCHIVE_TREE;
    let mut out = if tree {
        b"agent-install-action-v2\0".to_vec()
    } else {
        b"agent-install-action-v1\0".to_vec()
    };
    for x in [
        &a.node_id,
        &a.name,
        &a.display,
        &a.version,
        &a.installed_version,
    ] {
        field(&mut out, x.as_bytes());
    }
    field(&mut out, a.change.to_string().as_bytes());
    for x in [
        &a.installer,
        &a.platform,
        &a.url,
        &a.sha256,
        &a.archive_path,
        &a.publisher,
        &a.publisher_key,
        &a.signature_key,
        &a.target_dir,
        &a.launcher,
    ] {
        field(&mut out, x.as_bytes());
    }
    field(&mut out, a.list_version.to_string().as_bytes());
    field(&mut out, a.verify_args.len().to_string().as_bytes());
    for arg in &a.verify_args {
        field(&mut out, arg.as_bytes());
    }
    if tree {
        field(&mut out, a.archive_root.as_bytes());
        field(&mut out, a.files.len().to_string().as_bytes());
        for f in &a.files {
            field(&mut out, f.path.as_bytes());
            field(&mut out, if f.exec { b"1" } else { b"0" });
        }
    }
    out
}

/// The signed bytes of an `AgentInstall`: `agent-install-v1`, one NUL byte, then `F(node_id) F(name) F(version) F(hex(action_hash))
/// F(nonce) F(expires_at_ms)`, the hash in lowercase hex.
pub fn signed_message(
    node_id: &str,
    name: &str,
    version: &str,
    action_hash: &[u8],
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let hash: String = action_hash.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = b"agent-install-v1\0".to_vec();
    for x in [
        node_id,
        name,
        version,
        &hash,
        nonce,
        &expires_at_ms.to_string(),
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}
