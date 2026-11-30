//! ADR-0141: the latest GitHub summaries, indexed by reporting machine and project.

use std::sync::Arc;

use agora_protocol::v1::{GitHubPollState, GitHubStateReported, ProjectGitHubResult};

use crate::projection::View;

const MAX_BINDINGS: usize = 16;
const MAX_ROWS: usize = 100;

impl View {
    pub(crate) fn remember_github(&mut self, node: &str, update: &GitHubStateReported) {
        if node.is_empty()
            || update.project_id.is_empty()
            || update.project_id.len() > 512
            || update.project_id.chars().any(char::is_control)
            || update.repository_id == 0
        {
            return;
        }
        let key = (
            node.to_string(),
            agora_core::fold_project_id(&update.project_id).into_owned(),
        );
        if update.state() == GitHubPollState::Removed {
            Arc::make_mut(&mut self.github).remove(&key);
            return;
        }
        if !valid_repository(&update.repository)
            && !(update.repository.is_empty() && update.checked_at_ms == 0)
        {
            return;
        }
        if update.pull_requests.len() > MAX_ROWS
            || update.issues.len() > MAX_ROWS
            || update
                .pull_requests
                .iter()
                .chain(&update.issues)
                .any(|row| row.number == 0 || row.title.len() > 960)
        {
            return;
        }
        if !self.github.contains_key(&key)
            && self
                .github
                .keys()
                .filter(|(source, _)| source == node)
                .count()
                >= MAX_BINDINGS
        {
            return;
        }
        let mut state = update.clone();
        state.project_id.clone_from(&key.1);
        Arc::make_mut(&mut self.github).insert(key, state);
    }

    pub(crate) fn github_project(
        &self,
        project: &str,
        allowed: impl Fn(&str) -> bool,
    ) -> ProjectGitHubResult {
        let mut matches = self.github.iter().filter_map(|((node, id), summary)| {
            if id != project || !allowed(node) {
                return None;
            }
            let known = self.nodes.get(node).filter(|n| !n.forgotten)?;
            // A machine can speak only for its configured project. A guessed or mistyped project id from a machine that has no
            // workspace or checkout for it cannot publish repository data to that project's readers.
            let hosts = self
                .checkouts
                .values()
                .any(|(host, p, _)| host == node && p == project)
                || self
                    .workspaces
                    .values()
                    .any(|w| w.node_id == *node && w.project_id == project);
            hosts.then_some((node, known, summary))
        });
        let Some((node, known, summary)) = matches.next() else {
            return ProjectGitHubResult::default();
        };
        if matches.next().is_some() {
            return ProjectGitHubResult {
                conflicting_bindings: true,
                ..Default::default()
            };
        }
        ProjectGitHubResult {
            summary: Some(summary.clone()),
            node_id: node.clone(),
            online: known.online,
            ..Default::default()
        }
    }
}

pub(crate) fn valid_repository(name: &str) -> bool {
    name.len() <= 128
        && name.split_once('/').is_some_and(|(owner, repo)| {
            [owner, repo].into_iter().all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::{self, event::Body};

    fn apply(view: &mut View, node: &str, body: Body) {
        view.apply(&v1::Event {
            producer_id: node.into(),
            body: Some(body),
            ..Default::default()
        });
    }

    fn online(view: &mut View, node: &str) {
        apply(
            view,
            node,
            Body::NodeOnline(v1::NodeOnline {
                node_id: node.into(),
                ..Default::default()
            }),
        );
    }

    fn report(view: &mut View, node: &str, id: u64) {
        apply(
            view,
            node,
            Body::GithubStateReported(GitHubStateReported {
                project_id: "p".into(),
                repository_id: id,
                repository: "owner/repo".into(),
                checked_at_ms: 10,
                state: GitHubPollState::Current.into(),
                ..Default::default()
            }),
        );
    }

    fn checkout(view: &mut View, node: &str) {
        apply(
            view,
            node,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        );
    }

    #[test]
    fn a_project_grant_is_for_the_binding_machine_and_a_non_host_cannot_publish() {
        let mut view = View::default();
        for node in ["bound", "neighbor"] {
            online(&mut view, node);
        }
        checkout(&mut view, "bound");
        report(&mut view, "bound", 10);
        report(&mut view, "neighbor", 20);
        assert_eq!(view.github_project("p", |_| true).node_id, "bound");
        assert!(view
            .github_project("p", |node| node == "neighbor")
            .summary
            .is_none());
        checkout(&mut view, "neighbor");
        assert!(view.github_project("p", |_| true).conflicting_bindings);
        assert_eq!(
            view.github_project("p", |node| node == "neighbor").node_id,
            "neighbor"
        );
    }

    #[test]
    fn offline_reads_keep_the_last_sample_and_a_restart_without_a_binding_clears_it() {
        let mut view = View::default();
        online(&mut view, "bound");
        checkout(&mut view, "bound");
        report(&mut view, "bound", 10);
        apply(
            &mut view,
            "bound",
            Body::NodeOffline(v1::NodeOffline {
                node_id: "bound".into(),
            }),
        );
        let cached = view.github_project("p", |_| true);
        assert!(cached.summary.is_some());
        assert!(!cached.online);
        online(&mut view, "bound");
        assert!(view.github_project("p", |_| true).summary.is_none());
    }
}
