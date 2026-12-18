import { describe, expect, it } from 'vitest';
import { isLocalReviewGrantPending, pickupAgentKinds } from './App';

describe('App pickup kinds and local review grant pending fold projectId', () => {
  it('matches agent kinds across folded remote project ids and keeps unrelated projects out', () => {
    const agents = [
      { projectId: 'github.com/Acme/Repo#abc123', kind: 'codex' },
      { projectId: 'github.com/acme/other#abc123', kind: 'claude' },
      { projectId: 'github.com/acme/repo#abc123', kind: '' },
    ];
    expect(pickupAgentKinds(agents, 'github.com/acme/repo#abc123')).toEqual(['codex']);
    expect(pickupAgentKinds(agents, 'github.com/acme/other#abc123')).toEqual(['claude']);
  });

  it('matches pending local review grant across folded remote project ids and rejects mismatched writer/task', () => {
    const grantAsk = {
      node: 'n1',
      body: {
        localTaskReviewDecide: {
          projectId: 'github.com/Acme/Repo#abc123',
          taskId: 't-1',
          reportRevision: '3',
        },
      },
    };
    expect(
      isLocalReviewGrantPending(grantAsk, 'n1', {
        projectId: 'github.com/acme/repo#abc123',
        taskId: 't-1',
        reportRevision: '3',
      }),
    ).toBe(true);
    expect(
      isLocalReviewGrantPending(grantAsk, 'n2', {
        projectId: 'github.com/acme/repo#abc123',
        taskId: 't-1',
        reportRevision: '3',
      }),
    ).toBe(false);
    expect(
      isLocalReviewGrantPending(grantAsk, 'n1', {
        projectId: 'github.com/acme/other#abc123',
        taskId: 't-1',
        reportRevision: '3',
      }),
    ).toBe(false);
  });
});
