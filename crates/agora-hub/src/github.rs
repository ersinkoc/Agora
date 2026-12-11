//! GitHub summaries and verified delivery facts, indexed by reporting machine and project.

use std::collections::VecDeque;
use std::sync::Arc;

use agora_protocol::v1::{
    git_hub_delivery_fact::Subject, GitHubDeliveryObserved, GitHubItemDeliveryAction,
    GitHubItemKind, GitHubPollState, GitHubStateReported, ProjectGitHubResult,
};

use crate::projection::View;

const MAX_BINDINGS: usize = 16;
const MAX_ROWS: usize = 100;

const RECENT_DELIVERIES: usize = 32;
const MAX_DELIVERY_HISTORY: usize = 256;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DeliveryHistory {
    latest_position: u64,
    receipts: VecDeque<GitHubDeliveryObserved>,
}

fn valid_delivery(receipt: &GitHubDeliveryObserved) -> bool {
    if receipt.repository_id == 0
        || receipt.installation_id == 0
        || receipt.project_id.is_empty()
        || receipt.project_id.len() > 512
        || receipt.delivery_id.len() != 36
        || !receipt.delivery_id.bytes().enumerate().all(|(index, ch)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                ch == b'-'
            } else {
                matches!(ch, b'0'..=b'9' | b'a'..=b'f')
            }
        })
        || receipt.body_sha256.len() != 32
    {
        return false;
    }
    let Some(fact) = &receipt.fact else {
        return false;
    };
    if fact.received_at_ms == 0
        || fact.actor_login.len() > 69
        || !fact
            .actor_login
            .strip_suffix("[bot]")
            .unwrap_or(&fact.actor_login)
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
    {
        return false;
    }
    match &fact.subject {
        Some(Subject::Item(item)) => {
            use GitHubItemDeliveryAction as Action;
            (1..=i32::MAX as u32).contains(&item.number)
                && match item.action() {
                    Action::Opened | Action::Edited | Action::Reopened | Action::Closed => {
                        matches!(
                            item.kind(),
                            GitHubItemKind::Issue | GitHubItemKind::PullRequest
                        )
                    }
                    Action::Merged
                    | Action::Synchronized
                    | Action::ReadyForReview
                    | Action::ConvertedToDraft => item.kind() == GitHubItemKind::PullRequest,
                    Action::Unspecified => false,
                }
        }
        Some(Subject::Push(push)) => {
            push.full_ref.len() <= 255
                && !push.full_ref.chars().any(char::is_control)
                && ["refs/heads/", "refs/tags/"].iter().any(|prefix| {
                    push.full_ref
                        .strip_prefix(prefix)
                        .is_some_and(|tail| !tail.is_empty())
                })
                && matches!(push.object_id.len(), 40 | 64)
                && push
                    .object_id
                    .bytes()
                    .all(|ch| matches!(ch, b'0'..=b'9' | b'a'..=b'f'))
                && push.object_id.bytes().any(|ch| ch != b'0')
        }
        None => false,
    }
}

impl View {
    pub(crate) fn remember_github_delivery(
        &mut self,
        node: &str,
        receipt: &GitHubDeliveryObserved,
        position: u64,
    ) {
        if !valid_delivery(receipt) {
            return;
        }
        let key = (
            node.to_string(),
            agora_core::fold_project_id(&receipt.project_id).into_owned(),
        );
        if !self
            .github
            .get(&key)
            .is_some_and(|binding| binding.repository_id == receipt.repository_id)
        {
            return;
        }
        if self.github_deliveries.get(&key).is_some_and(|history| {
            history.receipts.iter().any(|previous| {
                previous.delivery_id == receipt.delivery_id
                    || previous.body_sha256 == receipt.body_sha256
            })
        }) {
            return;
        }
        let histories = Arc::make_mut(&mut self.github_deliveries);
        if histories.len() >= MAX_DELIVERY_HISTORY && !histories.contains_key(&key) {
            if let Some(oldest) = histories
                .iter()
                .min_by_key(|(_, history)| history.latest_position)
                .map(|(key, _)| key.clone())
            {
                histories.remove(&oldest);
            }
        }
        let history = Arc::make_mut(histories.entry(key).or_default());
        history.latest_position = position;
        if history.receipts.len() == RECENT_DELIVERIES {
            history.receipts.pop_back();
        }
        history.receipts.push_front(receipt.clone());
    }

    fn remove_other_repository_history(&mut self, key: &(String, String), repository: u64) {
        if self.github_deliveries.get(key).is_some_and(|history| {
            history
                .receipts
                .front()
                .is_some_and(|receipt| receipt.repository_id != repository)
        }) {
            Arc::make_mut(&mut self.github_deliveries).remove(key);
        }
    }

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
            Arc::make_mut(&mut self.github_deliveries).remove(&key);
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
        self.remove_other_repository_history(&key, update.repository_id);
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
            // ADR-0172: a binding through the machine's own `gh` login never writes.
            read_only: summary.read_only,
            node_id: node.clone(),
            online: known.online,
            recent_deliveries: self
                .github_deliveries
                .get(&(node.clone(), project.to_string()))
                .into_iter()
                .flat_map(|history| &history.receipts)
                .filter(|receipt| receipt.repository_id == summary.repository_id)
                .filter_map(|receipt| receipt.fact.clone())
                .collect(),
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
    fn github_delivery_history_is_scoped_deduplicated_and_keeps_pushes_separate_from_polls() {
        let mut view = View::default();
        for node in ["bound", "neighbor"] {
            online(&mut view, node);
        }
        checkout(&mut view, "bound");
        report(&mut view, "bound", 14);
        let receipt = |n: u8, at_ms| v1::GitHubDeliveryObserved {
            project_id: "p".into(),
            repository_id: 14,
            installation_id: 25,
            delivery_id: format!("01234567-89ab-cdef-0123-{n:012x}"),
            body_sha256: vec![n; 32],
            fact: Some(v1::GitHubDeliveryFact {
                received_at_ms: at_ms,
                actor_login: "some-user".into(),
                subject: Some(Subject::Push(v1::GitHubPushDelivery {
                    full_ref: "refs/heads/main".into(),
                    object_id: format!("{n:040x}"),
                })),
            }),
        };
        let observed = |view: &mut View, node, receipt| {
            apply(view, node, Body::GithubDeliveryObserved(receipt));
        };
        observed(&mut view, "neighbor", receipt(1, 200));
        observed(
            &mut view,
            "bound",
            v1::GitHubDeliveryObserved {
                repository_id: 9,
                ..receipt(1, 200)
            },
        );
        let mut malformed = receipt(1, 200);
        malformed.body_sha256.clear();
        observed(&mut view, "bound", malformed);
        assert!(view
            .github_project("p", |_| true)
            .recent_deliveries
            .is_empty());
        let first = receipt(1, 200);
        observed(&mut view, "bound", first.clone());
        observed(
            &mut view,
            "bound",
            v1::GitHubDeliveryObserved {
                delivery_id: receipt(7, 210).delivery_id,
                ..first.clone()
            },
        );
        observed(
            &mut view,
            "bound",
            v1::GitHubDeliveryObserved {
                body_sha256: vec![8; 32],
                ..first.clone()
            },
        );
        let late = receipt(2, 100);
        observed(&mut view, "bound", late.clone());
        let result = view.github_project("p", |_| true);
        assert_eq!(
            result.summary.as_ref().map(|summary| summary.checked_at_ms),
            Some(10)
        );
        assert_eq!(
            result.recent_deliveries,
            [late.fact, first.fact]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        );
        assert!(view
            .github_project("p", |node| node == "neighbor")
            .recent_deliveries
            .is_empty());

        // Reconnecting may temporarily clear the tracking report. Restating that binding
        // recovers its historical facts without accepting another copy of a replay.
        online(&mut view, "bound");
        assert!(view
            .github_project("p", |_| true)
            .recent_deliveries
            .is_empty());
        report(&mut view, "bound", 14);
        observed(&mut view, "bound", receipt(2, 300));
        assert_eq!(
            view.github_project("p", |_| true).recent_deliveries,
            result.recent_deliveries
        );

        for n in 3..=40 {
            observed(&mut view, "bound", receipt(n, u64::from(n) + 300));
        }
        assert_eq!(
            view.github_project("p", |_| true).recent_deliveries.len(),
            RECENT_DELIVERIES
        );
        report(&mut view, "bound", 15);
        assert!(view
            .github_project("p", |_| true)
            .recent_deliveries
            .is_empty());
        report(&mut view, "bound", 14);
        assert!(view
            .github_project("p", |_| true)
            .recent_deliveries
            .is_empty());
    }

    #[test]
    fn local_git_and_a_poll_without_a_delivery_cannot_confirm_publication() {
        let mut view = View::default();
        online(&mut view, "bound");
        checkout(&mut view, "bound");
        report(&mut view, "bound", 14);
        apply(
            &mut view,
            "bound",
            Body::WorktreeCreated(v1::WorktreeCreated {
                worktree_id: "worktree".into(),
                checkout_id: "c".into(),
                path: "/checkout".into(),
                branch: "main".into(),
            }),
        );

        // A commit remains in local history even if a pre-push hook aborts transmission.
        let oid = "0123456789abcdef0123456789abcdef01234567";
        apply(
            &mut view,
            "bound",
            Body::GitStatusChanged(v1::GitStatusChanged {
                worktree_id: "worktree".into(),
                head_commit: oid.into(),
                ..Default::default()
            }),
        );
        assert_eq!(view.worktrees["bound/worktree"].head_commit, oid);
        assert!(view
            .github_project("p", |_| true)
            .recent_deliveries
            .is_empty());

        // The next poll reconciles missed item changes. Only a separate verified
        // delivery can provide evidence of a published object.
        apply(
            &mut view,
            "bound",
            Body::GithubStateReported(GitHubStateReported {
                project_id: "p".into(),
                repository: "owner/repo".into(),
                repository_id: 14,
                state: GitHubPollState::Current.into(),
                checked_at_ms: 20,
                issues: vec![v1::GitHubItem {
                    number: 7,
                    title: "Recovered by the poll".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
        let project = view.github_project("p", |_| true);
        let issue = project
            .summary
            .as_ref()
            .and_then(|summary| summary.issues.first());
        assert_eq!(issue.map(|issue| issue.number), Some(7));
        assert!(project.recent_deliveries.is_empty());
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
