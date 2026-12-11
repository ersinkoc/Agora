//! ADR-0172 decision 5: the only client a `gh` binding reads through. The `gh` token is broad (it can push, merge and delete), so
//! this type lets exactly two kinds of request through to GitHub: a GET of one repository (by its numeric id, or by owner/name when
//! connecting), and the module's own fixed read-only GraphQL query (`super::QUERY`) with its variables. Anything else is refused
//! before it leaves the machine, whatever a caller passes.

use serde_json::Value;

use super::{repository_name, GetGitHub, PollError, Response, QUERY};

pub(crate) struct GhRead<'a, A>(pub(crate) &'a A);

/// What GitHub says of a repository, read with the machine's login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repository {
    /// GitHub's numeric id, which stays across renames and transfers.
    pub(crate) id: u64,
    /// The GraphQL node id the read query starts from.
    pub(crate) node_id: String,
    /// `owner/name` as GitHub spells it now.
    pub(crate) full_name: String,
    pub(crate) private: bool,
}

/// `/repositories/<digits>` or `/repos/<owner>/<name>`, and nothing else (no query string, no other segment).
fn readable_path(path: &str) -> bool {
    if let Some(id) = path.strip_prefix("/repositories/") {
        return !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    }
    path.strip_prefix("/repos/").is_some_and(repository_name)
}

/// The body the poll sends: exactly `{"query": QUERY, "variables": {...}}`.
fn the_read_query(body: &Value) -> bool {
    body.as_object().is_some_and(|object| {
        object.len() == 2
            && object.get("query").and_then(Value::as_str) == Some(QUERY)
            && object.get("variables").is_some_and(Value::is_object)
    })
}

impl<A: GetGitHub> GetGitHub for GhRead<'_, A> {
    fn request(
        &self,
        path: &str,
        credential: &str,
        post: Option<Value>,
    ) -> Result<Response, PollError> {
        let allowed = match &post {
            None => readable_path(path),
            Some(body) => path == "/graphql" && the_read_query(body),
        };
        if !allowed {
            return Err(PollError::Unavailable);
        }
        self.0.request(path, credential, post)
    }
}

impl<A: GetGitHub> GhRead<'_, A> {
    /// The repository at `path` (one of the two readable forms).
    fn repository_at(&self, path: &str, token: &str) -> Result<Repository, PollError> {
        let value = self.request(path, token, None)?.into_json()?;
        let repository = Repository {
            id: value["id"]
                .as_u64()
                .filter(|id| *id != 0)
                .ok_or(PollError::Unavailable)?,
            node_id: value["node_id"]
                .as_str()
                .filter(|s| {
                    !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| b.is_ascii_graphic())
                })
                .ok_or(PollError::Unavailable)?
                .to_owned(),
            full_name: value["full_name"]
                .as_str()
                .filter(|s| repository_name(s))
                .ok_or(PollError::Unavailable)?
                .to_owned(),
            private: value["private"].as_bool().ok_or(PollError::Unavailable)?,
        };
        Ok(repository)
    }

    /// A bound repository by its numeric id (it follows renames and transfers).
    pub(crate) fn repository_by_id(&self, id: u64, token: &str) -> Result<Repository, PollError> {
        let repository = self.repository_at(&format!("/repositories/{id}"), token)?;
        (repository.id == id)
            .then_some(repository)
            .ok_or(PollError::Unavailable)
    }

    /// The repository a folder's origin names, when connecting (`owner/name` checked by `repository_name`).
    pub(crate) fn repository_by_name(
        &self,
        name: &str,
        token: &str,
    ) -> Result<Repository, PollError> {
        if !repository_name(name) {
            return Err(PollError::Unavailable);
        }
        self.repository_at(&format!("/repos/{name}"), token)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<(String, Option<Value>)>>,
        reply: Value,
    }

    impl GetGitHub for Fake {
        fn request(
            &self,
            path: &str,
            _credential: &str,
            post: Option<Value>,
        ) -> Result<Response, PollError> {
            self.calls.borrow_mut().push((path.into(), post));
            Ok(Response {
                status: 200,
                retry_after: None,
                value: self.reply.clone(),
            })
        }
    }

    #[test]
    fn the_query_reads_and_never_writes() {
        let query = QUERY.trim_start();
        assert!(query.starts_with("query "), "{query}");
        assert!(!QUERY.to_ascii_lowercase().contains("mutation"));
        assert!(!QUERY.to_ascii_lowercase().contains("subscription"));
        // One operation only.
        assert_eq!(QUERY.matches("query ").count(), 1);
    }

    #[test]
    fn only_a_repository_get_and_the_fixed_query_leave_the_machine() {
        let fake = Fake::default();
        let gh = GhRead(&fake);
        let body = |query: &str| json!({"query": query, "variables": {"id": "R_1"}});
        // Let through.
        assert!(gh.request("/repositories/14", "t", None).is_ok());
        assert!(gh.request("/repos/Owner/Repo", "t", None).is_ok());
        assert!(gh.request("/graphql", "t", Some(body(QUERY))).is_ok());
        assert_eq!(fake.calls.borrow().len(), 3);
        // Refused before any request: another path, a query string, another body, a write, an extra key.
        for (path, post) in [
            ("/user", None),
            ("/repositories/14/collaborators", None),
            ("/repositories/14?x=1", None),
            ("/repositories/", None),
            ("/repos/Owner/Repo/merges", None),
            ("/repos/Owner", None),
            ("/graphql", None),
            (
                "/graphql",
                Some(body(
                    "mutation { deleteRepository(input: {}) { clientMutationId } }",
                )),
            ),
            ("/graphql", Some(body(&format!("{QUERY} mutation {{ x }}")))),
            (
                "/graphql",
                Some(json!({"query": QUERY, "variables": {}, "operationName": "x"})),
            ),
            ("/graphql", Some(json!({"query": QUERY, "variables": "x"}))),
            ("/graphql", Some(json!({"query": QUERY}))),
            ("/repos/Owner/Repo/pulls/1/merge", Some(json!({}))),
            ("/repositories/14", Some(json!({}))),
        ] {
            assert!(
                matches!(gh.request(path, "t", post), Err(PollError::Unavailable)),
                "{path}"
            );
        }
        assert_eq!(fake.calls.borrow().len(), 3);
    }

    /// agent-224's review: any GraphQL but the module's own constant is refused, however close to it: every one-byte change of the query
    /// (a byte dropped, a byte added, a byte replaced), a copy around it, and the same query sent to another path.
    #[test]
    fn no_graphql_but_the_constant_leaves_the_machine() {
        let fake = Fake::default();
        let gh = GhRead(&fake);
        let send = |query: String| {
            gh.request(
                "/graphql",
                "t",
                Some(json!({"query": query, "variables": {"id": "R_1"}})),
            )
        };
        let bytes = QUERY.as_bytes();
        for at in 0..bytes.len() {
            let mut dropped = bytes.to_vec();
            dropped.remove(at);
            let mut added = bytes.to_vec();
            added.insert(at, b' ');
            let mut replaced = bytes.to_vec();
            replaced[at] = if replaced[at] == b'x' { b'y' } else { b'x' };
            for changed in [dropped, added, replaced] {
                let changed = String::from_utf8(changed).unwrap();
                assert!(
                    matches!(send(changed), Err(PollError::Unavailable)),
                    "byte {at}"
                );
            }
        }
        for around in [
            format!("{QUERY} "),
            format!(" {QUERY}"),
            format!("{QUERY}{QUERY}"),
            String::new(),
        ] {
            assert!(matches!(send(around), Err(PollError::Unavailable)));
        }
        let body = json!({"query": QUERY, "variables": {"id": "R_1"}});
        for path in ["/graphql/", "/GRAPHQL", "/graphql?x=1", "/api/graphql", ""] {
            assert!(
                matches!(
                    gh.request(path, "t", Some(body.clone())),
                    Err(PollError::Unavailable)
                ),
                "{path}"
            );
        }
        assert!(fake.calls.borrow().is_empty());
        assert!(send(QUERY.to_string()).is_ok());
    }

    /// The poll's own request passes the guard unchanged: a gh binding reads the same open work an App binding does.
    #[test]
    fn the_poll_reads_through_the_guard() {
        let fake = Fake {
            reply: json!({"data": {"node": {"id": "R_14", "nameWithOwner": "Owner/Repo",
                "pullRequests": {"nodes": [], "pageInfo": {"hasNextPage": false, "endCursor": null}},
                "issues": {"nodes": [{"number": 3, "title": "Bug"}], "pageInfo": {"hasNextPage": false, "endCursor": null}}}}}),
            ..Default::default()
        };
        let state = super::super::poll_repository(&GhRead(&fake), "t", "R_14", "id:p", 14).unwrap();
        assert_eq!(state.repository, "Owner/Repo");
        assert_eq!(state.repository_id, 14);
        assert_eq!(state.issues.len(), 1);
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "/graphql");
    }

    #[test]
    fn a_repository_is_read_by_id_or_by_name() {
        let fake = Fake {
            reply: json!({"id": 14, "node_id": "R_14", "full_name": "Owner/Renamed", "private": true, "permissions": {"push": true}}),
            ..Default::default()
        };
        let gh = GhRead(&fake);
        let repository = Repository {
            id: 14,
            node_id: "R_14".into(),
            full_name: "Owner/Renamed".into(),
            private: true,
        };
        assert_eq!(gh.repository_by_id(14, "t").unwrap(), repository);
        assert_eq!(
            gh.repository_by_name("Owner/Repo", "t").unwrap(),
            repository
        );
        // Another id than the one asked for, or a name that is not owner/name.
        assert!(gh.repository_by_id(15, "t").is_err());
        assert!(gh.repository_by_name("Owner/Repo/x", "t").is_err());
        assert_eq!(fake.calls.borrow()[0].0, "/repositories/14");
        assert_eq!(fake.calls.borrow()[1].0, "/repos/Owner/Repo");
        // A reply without its fields is no repository.
        let bare = Fake {
            reply: json!({"id": 14, "full_name": "Owner/Repo", "private": false}),
            ..Default::default()
        };
        assert!(GhRead(&bare).repository_by_id(14, "t").is_err());
    }
}
