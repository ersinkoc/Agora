//! ADR-0172: the bytes a trusted device signs for a `ProjectGitHubConnect` sent over the hub (`project-github-connect-v1`). One place
//! for the node; the web window builds the same bytes (vectors: `schema/fixtures/signing/project-github-connect-v1.json`). Pure: no
//! I/O.
//!
//! It binds every field the node acts on: the machine, the project and the repository the owner saw in the plan. A hub can neither
//! move the connect to another machine or project nor swap the repository; the node still checks that its own folder's `origin`
//! names that repository. The nonce and expiry are in the signed bytes, checked as a directory action's are (the same single-use nonce
//! cache).

use crate::signing::field;

/// The signed bytes of a `ProjectGitHubConnect`: `project-github-connect-v1`, one NUL byte, then `F(node_id) F(project_id)
/// F(repository) F(nonce) F(expires_at_ms)`, the expiry as a canonical decimal.
pub fn project_github_connect_message(
    node_id: &str,
    project_id: &str,
    repository: &str,
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let mut out = b"project-github-connect-v1\0".to_vec();
    for x in [
        node_id,
        project_id,
        repository,
        nonce,
        &expires_at_ms.to_string(),
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn its_domain_is_its_own() {
        let bytes = project_github_connect_message("n", "id:p", "owner/repo", NONCE, 1);
        assert!(bytes.starts_with(b"project-github-connect-v1\0"));
        assert!(!bytes.starts_with(b"directory-action-v1"));
        assert!(!bytes.starts_with(b"repo-clone-v1"));
    }

    #[test]
    fn every_field_counts_and_none_can_move_into_another() {
        let base = project_github_connect_message("n", "id:p", "owner/repo", NONCE, 1);
        for other in [
            project_github_connect_message("m", "id:p", "owner/repo", NONCE, 1),
            project_github_connect_message("n", "id:q", "owner/repo", NONCE, 1),
            project_github_connect_message("n", "id:p", "owner/other", NONCE, 1),
            project_github_connect_message("n", "id:p", "owner/repo", "f", 1),
            project_github_connect_message("n", "id:p", "owner/repo", NONCE, 2),
            // A part moved from one field to the next gives other bytes.
            project_github_connect_message("n", "id:powner", "/repo", NONCE, 1),
        ] {
            assert_ne!(other, base);
        }
    }
}
