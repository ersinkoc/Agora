// @vitest-environment jsdom
// ADR-0024 Amendment C, S4: what a project's Overview and its list row count, read from the window's state.
import { describe, expect, it } from 'vitest';
import { demoAgents, demoApprovals, demoBoards } from '../fixtures';
import { renderToStaticMarkup } from 'react-dom/server';
import { agentsOfProject, ProjectOverview, projectNeeds, reviewOf } from './projectOverview';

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

// The 0.3.89 polish pass (the maintainer's yes, 2026-12-20): an agent's state is a coloured word in its row's sub line and a shape at
// its end, never a pill beside its name, so a half-width card keeps the whole name.
describe('the Agents card of a project', () => {
  it('says each agent\'s machine and state under its name, the state in its colour, and its shape as the ring round its logo', () => {
    const board = demoBoards.find((b) => b.projectId === 'demo-login');
    if (!board) throw new Error('the demo has the login-fix board');
    const host = document.createElement('div');
    host.innerHTML = renderToStaticMarkup(<ProjectOverview board={board} state={{ fleet: demoAgents, approvals: demoApprovals, changed: [], now: Date.now() }} onNeeds={() => {}} onOpen={() => {}} />);
    const card = host.querySelector('[aria-label="Agents"]');
    if (!card) throw new Error('the Agents card');
    const amber = [...card.querySelectorAll('.kit-row')].find((r) => r.querySelector('.kit-row__label')?.textContent === 'claude · amber');
    expect(amber?.querySelector('.kit-row__sub')?.textContent).toBe('Laptop · Needs you');
    expect(amber?.querySelector('[data-project-agent-state]')?.className).toContain('kit-tone-needs');
    expect(amber?.querySelector<HTMLElement>('.state-ring')?.dataset.ring).toBe('needs-you');
    expect(amber?.querySelector('.kit-mark')).toBeNull();
    expect(card.querySelector('.kit-pill')).toBeNull();
    // t-19180: last heard at work, but its machine is offline now.
    const teal = [...card.querySelectorAll('.kit-row')].find((r) => r.querySelector('.kit-row__label')?.textContent === 'claude · teal');
    expect(teal?.querySelector('.kit-row__sub')?.textContent).toBe('Windows PC · Machine away');
    expect(teal?.querySelector('[data-project-agent-state]')?.className).not.toContain('working');
  });
});
