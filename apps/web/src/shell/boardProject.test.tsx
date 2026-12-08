// @vitest-environment jsdom
// t-4304 (UI round 3, R3-11 part 2; the frame's notes-199 "Board"): the Board's second area lists, under the projects, the shown project's
// Team and Workspaces (the old project dialog's tabs). A row opens its page in the main area; the project's own row goes back to the
// columns. All projects has no such rows.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { TeamContext, type TeamSource } from '../components/ProjectTeam';
import { teamKey, type TeamV } from '../net/team';
import { ALL_BOARDS, PLACES } from './places';
import { openBoardPage } from './boardProject';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: demoBoards,
  projects: [], now: 0, link: 'live', ...over,
});
const place = PLACES.find((p) => p.id === 'board');
if (!place?.Second) throw new Error('no Board place');
const { Main, Second } = place;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  openBoardPage('demo-login', 'columns');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
});

const props = (item?: string): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: 'board', item, go: vi.fn() },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const team: TeamV = {
  projectId: 'demo-login', writer: '', version: '3',
  members: [
    { identity: { node: 'laptop', agent: 'a1', firstRun: '01' }, role: 'leader' },
    { identity: { node: 'laptop', agent: 'a9', firstRun: '02' }, role: 'developer' },
    { identity: { node: 'winpc', agent: 'a8', firstRun: '03' }, role: 'reviewer' },
  ],
};
const source = (teams?: Map<string, TeamV>): TeamSource => ({
  ...(teams ? { teams } : {}), agents: [], online: new Set(), speaks: () => true,
});
const draw = (p: PlaceProps, teamSource?: TeamSource) => act(() => root.render(
  <TeamContext.Provider value={teamSource}><aside><Second {...p} /></aside><main><Main {...p} /></main></TeamContext.Provider>));
const row = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('aside [data-board-project-rows] button')].find((b) => b.textContent?.startsWith(name));

describe('the Board\'s second area has the shown project\'s Team and Workspaces (R3-11)', () => {
  it('lists Workspaces with its copies and machines, and opens it in the main area', () => {
    draw(props('demo-login'));
    expect(host.querySelector('aside')?.textContent).toContain(t('shell-board-project'));
    const workspaces = row(t('projects-tab-workspaces'));
    expect(workspaces?.textContent).toContain(t('shell-board-workspaces-line', { count: 2, machines: 2 }));
    expect(row(t('projects-tab-team'))).toBeUndefined();
    act(() => { workspaces?.click(); });
    expect(row(t('projects-tab-workspaces'))?.getAttribute('aria-current')).toBeTruthy();
    expect(host.querySelector('main')?.textContent).toContain(t('board-project-folders', { count: 2 }));
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main .shell-main__title')?.textContent).toBe('login-fix');
  });

  it('goes back to the columns from the project\'s own row', () => {
    draw(props('demo-login'));
    act(() => { row(t('projects-tab-workspaces'))?.click(); });
    const project = [...host.querySelectorAll<HTMLButtonElement>('aside button')].find((b) => b.textContent?.startsWith('login-fix'));
    act(() => { project?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).not.toBeNull();
  });

  it('lists Team with its leader and how many hold a role, where the team is offered, and opens it', () => {
    draw(props('demo-login'), source(new Map([[teamKey('demo-login', undefined), team]])));
    const teamRow = row(t('projects-tab-team'));
    expect(teamRow?.textContent).toContain(t('shell-board-team-line', { agent: 'a1', count: 3 }));
    act(() => { teamRow?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main [data-project-team]')).not.toBeNull();
  });

  it('says when no one holds a role yet', () => {
    draw(props('demo-login'), source());
    expect(row(t('projects-tab-team'))?.textContent).toContain(t('shell-board-team-none'));
  });

  it('has no project rows for All projects', () => {
    draw(props(ALL_BOARDS));
    expect(host.querySelector('aside [data-board-project-rows]')).toBeNull();
  });
});
