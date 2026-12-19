// @vitest-environment jsdom
// ADR-0024 Amendment C, S4: what a project's Overview and its list row count, read from the window's state.
import { describe, expect, it } from 'vitest';
import { demoAgents, demoApprovals, demoBoards } from '../fixtures';
import { agentsOfProject, projectNeeds, reviewOf } from './projectOverview';

describe('what a project\'s Overview counts', () => {
  it('takes the agents whose folder is in the project, and the closed ones only when asked', () => {
    const live = agentsOfProject(demoAgents, 'demo-login');
    expect(live.length).toBeGreaterThan(0);
    expect(live.every((a) => !a.closed && a.projectId === 'demo-login')).toBe(true);
    expect(agentsOfProject(demoAgents, 'demo-login', true).length).toBeGreaterThan(live.length);
    expect(agentsOfProject(demoAgents, 'nowhere')).toEqual([]);
  });

  it('counts the agents that wait and the requests of its agents, each once', () => {
    const waiting = demoAgents.filter((a) => a.projectId === 'demo-login' && a.state === 'needs-you').length;
    const asks = demoApprovals.filter((x) => demoAgents.some((a) => a.id === x.agentId && a.projectId === 'demo-login')).length;
    const n = projectNeeds({ fleet: demoAgents, approvals: demoApprovals }, 'demo-login');
    expect(n).toBeGreaterThanOrEqual(waiting);
    expect(n).toBeLessThanOrEqual(waiting + asks);
    expect(projectNeeds({ fleet: demoAgents, approvals: demoApprovals }, 'nowhere')).toBe(0);
  });

  it('counts the tasks in Review', () => {
    const board = demoBoards.find((b) => b.projectId === 'demo-login');
    expect(board && reviewOf(board)).toBe(board?.tasks.filter((x) => x.status === 'review').length);
    expect(reviewOf({ tasks: [] })).toBe(0);
  });
});
