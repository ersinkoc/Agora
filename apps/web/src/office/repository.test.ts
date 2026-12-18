import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { repositoryDeliveries, type RepositoryResult } from './repository';

const State = agora.v1.GitHubPollState;
const Check = agora.v1.GitHubChecks;
const previous: RepositoryResult = { nodeId: 'desk', online: true, summary: {
  projectId: 'p', repositoryId: 7, checkedAtMs: 100, state: State.GIT_HUB_POLL_STATE_CURRENT,
  pullRequests: [{ number: 12, title: 'Review', checks: Check.GIT_HUB_CHECKS_PENDING }],
  issues: [{ number: 8, title: 'Print report' }],
} };

function next(summary: Partial<NonNullable<RepositoryResult['summary']>>): RepositoryResult {
  return { ...previous, summary: { ...previous.summary, checkedAtMs: 200, ...summary } };
}

describe('GitHub deliveries in the Office', () => {
  it('shows only observed arrivals or updates after a baseline check', () => {
    const current = next({ pullRequests: [{ number: 12, title: 'Review', checks: Check.GIT_HUB_CHECKS_PASSING }],
      issues: [{ number: 10, title: 'New issue' }] });
    expect(repositoryDeliveries(undefined, current)).toEqual([]);
    expect(repositoryDeliveries(previous, current)).toEqual([
      { kind: 'pull', number: 12, title: 'Review', updated: true },
      { kind: 'issue', number: 10, title: 'New issue', updated: false },
    ]);
  });

  it('does not infer arrivals from a partial list or replay events after a binding, status or time change', () => {
    const issues = [{ number: 10, title: 'Old issue' }];
    const partial = { ...previous, summary: { ...previous.summary, issuesPartial: true } };
    expect(repositoryDeliveries(partial, next({ issues }))).toEqual([]);
    expect(repositoryDeliveries(previous, next({ issues, state: State.GIT_HUB_POLL_STATE_RATE_LIMITED }))).toEqual([]);
    expect(repositoryDeliveries(previous, next({ issues, checkedAtMs: 100 }))).toEqual([]);
    expect(repositoryDeliveries(previous, next({ issues, repositoryId: 8 }))).toEqual([]);
    expect(repositoryDeliveries(previous, { ...next({ issues }), nodeId: 'studio' })).toEqual([]);
    expect(repositoryDeliveries(previous, { ...next({ issues }), online: false })).toEqual([]);
  });

  it('delivers diffs when previous and current projectId differ only by folded remote case', () => {
    const prev: RepositoryResult = {
      nodeId: 'n1',
      online: true,
      conflictingBindings: false,
      summary: {
        projectId: 'github.com/Acme/Repo#root',
        repositoryId: 14,
        checkedAtMs: 100,
        state: State.GIT_HUB_POLL_STATE_CURRENT,
        issues: [],
      },
    };
    const curr: RepositoryResult = {
      nodeId: 'n1',
      online: true,
      conflictingBindings: false,
      summary: {
        projectId: 'github.com/acme/repo#root',
        repositoryId: 14,
        checkedAtMs: 200,
        state: State.GIT_HUB_POLL_STATE_CURRENT,
        issues: [{ number: 7, title: 'Fix' }],
      },
    };
    expect(repositoryDeliveries(prev, curr)).toEqual([
      { kind: 'issue', number: 7, title: 'Fix', updated: false },
    ]);
    expect(
      repositoryDeliveries(prev, {
        ...curr,
        summary: { ...curr.summary, projectId: 'github.com/acme/other#root' },
      }),
    ).toEqual([]);
  });
});
