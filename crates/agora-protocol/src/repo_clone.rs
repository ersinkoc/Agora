//! ADR-0171: the bytes a trusted device signs for a `FolderCreate` (`folder-create-v1`) and a `RepoClone` (`repo-clone-v1`) sent over
//! the hub. One place for the node; the web window builds the same bytes (vectors: `schema/fixtures/signing/folder-create-v1.json` and
//! `schema/fixtures/signing/repo-clone-v1.json`). Pure: no I/O.
//!
//! Each binds every field the node acts on: the machine, the folder, the name and, for a clone, the address exactly as the person typed
//! it, the branch and whether submodules come too. A hub can neither swap the address nor move the folder. The nonce and expiry are in
//! the signed bytes, checked as a directory action's are (the same single-use nonce cache).

use crate::signing::field;

fn flag(b: bool) -> &'static [u8] {
    if b {
        b"1"
    } else {
        b"0"
    }
}

/// The signed bytes of a `FolderCreate`: `folder-create-v1`, one NUL byte, then `F(node_id) F(parent) F(name) F(nonce)
/// F(expires_at_ms)`, the expiry as a canonical decimal.
pub fn folder_create_message(
    node_id: &str,
    parent: &str,
    name: &str,
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let mut out = b"folder-create-v1\0".to_vec();
    for x in [node_id, parent, name, nonce, &expires_at_ms.to_string()] {
        field(&mut out, x.as_bytes());
    }
    out
}

/// What a `RepoClone` asks for, as the window sent it (before the node normalizes the address).
#[derive(Debug, Clone, Copy)]
pub struct CloneRequest<'a> {
    pub node_id: &'a str,
    pub address: &'a str,
    pub parent: &'a str,
    pub name: &'a str,
    pub branch: &'a str,
    pub submodules: bool,
}

/// The signed bytes of a `RepoClone`: `repo-clone-v1`, one NUL byte, then `F(node_id) F(address) F(parent) F(name) F(branch)
/// F(submodules) F(nonce) F(expires_at_ms)`, the bool as `1` or `0`, the expiry as a canonical decimal.
pub fn repo_clone_message(c: &CloneRequest<'_>, nonce: &str, expires_at_ms: u64) -> Vec<u8> {
    let mut out = b"repo-clone-v1\0".to_vec();
    for x in [c.node_id, c.address, c.parent, c.name, c.branch] {
        field(&mut out, x.as_bytes());
    }
    field(&mut out, flag(c.submodules));
    field(&mut out, nonce.as_bytes());
    field(&mut out, expires_at_ms.to_string().as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "0123456789abcdef0123456789abcdef";

    fn clone() -> CloneRequest<'static> {
        CloneRequest {
            node_id: "n",
            address: "owner/repo",
            parent: "/home/a/src",
            name: "repo",
            branch: "",
            submodules: false,
        }
    }

    #[test]
    fn the_domains_differ_from_each_other_and_a_directory_action() {
        let folder = folder_create_message("n", "/home/a", "x", NONCE, 1);
        let repo = repo_clone_message(&clone(), NONCE, 1);
        assert!(folder.starts_with(b"folder-create-v1\0"));
        assert!(repo.starts_with(b"repo-clone-v1\0"));
        assert!(!folder.starts_with(b"directory-action-v1"));
    }

    #[test]
    fn a_name_cannot_move_into_the_folder_and_every_clone_field_counts() {
        // A separator moved from the name into the parent gives other bytes.
        assert_ne!(
            folder_create_message("n", "/home/a", "b/c", NONCE, 1),
            folder_create_message("n", "/home/a/b", "c", NONCE, 1)
        );
        let base = clone();
        let base_bytes = repo_clone_message(&base, NONCE, 1);
        for other in [
            CloneRequest {
                address: "other/repo",
                ..base
            },
            CloneRequest {
                parent: "/home/a",
                ..base
            },
            CloneRequest {
                name: "repo2",
                ..base
            },
            CloneRequest {
                branch: "main",
                ..base
            },
            CloneRequest {
                submodules: true,
                ..base
            },
        ] {
            assert_ne!(
                repo_clone_message(&other, NONCE, 1),
                base_bytes,
                "{other:?}"
            );
        }
        assert_ne!(repo_clone_message(&base, NONCE, 2), base_bytes);
    }
}
