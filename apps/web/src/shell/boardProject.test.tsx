// @vitest-environment jsdom
// t-10507 (was t-4304, R3-11): the shown project's Tasks, Team, Flow, Workspaces, GitHub and Board settings are views under its title in
// the main area (the old project dialog's tabs), not rows at the bottom of the second area. A view opens its page in place of the
// columns; Tasks goes back. GitHub and Board settings are in More. All projects has no views.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { TeamContext, type TeamSource } from '../components/ProjectTeam';
import { ProjectGitHubContext } from '../components/ProjectGitHub';
import { BoardReviewSwitchContext } from '../components/BoardReviewSwitch';
import { teamKey, type TeamV } from '../net/team';
import { ALL_BOARDS, PLACES } from './places';
import { openBoardPage } from './boardProject';
import { projectViewsOf, viewsThatFit } from './projectViews';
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
  ],
};
const source = (teams?: Map<string, TeamV>): TeamSource => ({
  ...(teams ? { teams } : {}), agents: [], online: new Set(), speaks: () => true,
});
const github = { command: () => new Promise<never>(() => {}), live: true };
const draw = (p: PlaceProps, opts: { team?: TeamSource; more?: boolean } = {}) => act(() => root.render(
  <ProjectGitHubContext.Provider value={opts.more ? github : undefined}>
    <BoardReviewSwitchContext.Provider value={opts.more ? {} : undefined}>
      <TeamContext.Provider value={opts.team}><aside><Second {...p} /></aside><main><Main {...p} /></main></TeamContext.Provider>
    </BoardReviewSwitchContext.Provider>
  </ProjectGitHubContext.Provider>));
const views = () => host.querySelector('main [data-project-views]');
const view = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('main [data-project-views] [data-project-view]')].find((b) => b.textContent === name);
const pressed = () => [...host.querySelectorAll<HTMLButtonElement>('main [data-project-views] [aria-pressed="true"]')].map((b) => b.textContent);
const more = () => host.querySelector<HTMLButtonElement>('main [data-project-views-more] button');

describe('the shown project\'s views under its title (t-10507)', () => {
  it('has Tasks and Workspaces under the title, opens Workspaces in place of the columns, and goes back from Tasks', () => {
    draw(props('demo-login'));
    expect(views()).not.toBeNull();
    expect(views()?.previousElementSibling?.querySelector('.shell-main__title')?.textContent).toBe('login-fix');
    expect(pressed()).toEqual([t('projects-tab-tasks')]);
    expect(view(t('projects-tab-team'))).toBeUndefined();
    act(() => { view(t('projects-tab-workspaces'))?.click(); });
    expect(pressed()).toEqual([t('projects-tab-workspaces')]);
    expect(host.querySelector('main')?.textContent).toContain(t('board-project-folders', { count: 2 }));
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main .shell-main__title')?.textContent).toBe('login-fix');
    act(() => { view(t('projects-tab-tasks'))?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).not.toBeNull();
  });

  it('goes back to the columns from the project\'s own row too', () => {
    draw(props('demo-login'));
    act(() => { view(t('projects-tab-workspaces'))?.click(); });
    const project = [...host.querySelectorAll<HTMLButtonElement>('aside button')].find((b) => b.textContent?.startsWith('login-fix'));
    act(() => { project?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).not.toBeNull();
  });

  it('has Team where the team is offered, and opens it', () => {
    draw(props('demo-login'), { team: source(new Map([[teamKey('demo-login', undefined), team]])) });
    act(() => { view(t('projects-tab-team'))?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main [data-project-team]')).not.toBeNull();
  });

  it('keeps GitHub and Board settings in More, and More names the one chosen from it', () => {
    draw(props('demo-login'), { more: true });
    expect(view(t('projects-tab-github'))).toBeUndefined();
    expect(more()?.getAttribute('aria-label')).toBe(t('projects-tab-more'));
    act(() => { more()?.click(); });
    const items = [...document.querySelectorAll<HTMLButtonElement>('[role="menu"] [role="menuitemradio"]')];
    expect(items.map((b) => b.textContent)).toEqual([t('projects-tab-github'), t('projects-tab-settings')]);
    act(() => { items[1]?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main')?.textContent).toContain(t('board-review-label'));
    expect(more()?.getAttribute('aria-label')).toBe(t('projects-tab-more-on', { name: t('projects-tab-settings') }));
    expect(more()?.className).toContain('project-views__btn--on');
    expect(pressed()).toEqual([]);
  });

  it('shows the columns when the page kept for the project is no longer offered', () => {
    act(() => { openBoardPage('demo-login', 'settings'); });
    draw(props('demo-login'));
    expect(more()).toBeNull();
    expect(pressed()).toEqual([t('projects-tab-tasks')]);
    expect(host.querySelector('main [data-board-lanes]')).not.toBeNull();
  });

  it('leaves the second area to the projects and Show, and has no views for All projects', () => {
    draw(props('demo-login'));
    expect(host.querySelector('aside')?.textContent).not.toContain(t('projects-tab-workspaces'));
    act(() => root.unmount());
    root = createRoot(host);
    draw(props(ALL_BOARDS));
    expect(views()).toBeNull();
  });
});

describe('which views a project has, and how many fit', () => {
  it('offers GitHub and Board settings on a shared board only', () => {
    const all = { team: true, flow: true, github: true, settings: true };
    expect(projectViewsOf({}, all)).toEqual(['columns', 'team', 'flow', 'workspaces', 'github', 'settings']);
    expect(projectViewsOf({ writer: { id: 'n', name: 'laptop' } }, all)).toEqual(['columns', 'team', 'flow', 'workspaces']);
    expect(projectViewsOf({}, { team: false, flow: false, github: false, settings: false })).toEqual(['columns', 'workspaces']);
  });

  it('keeps every view that fits beside More, and Tasks always', () => {
    expect(viewsThatFit([80, 50, 50, 120], 60, 1000, true)).toBe(4);
    expect(viewsThatFit([80, 50, 50, 120], 60, 310, false)).toBe(4);
    // 80+50+50 and More (each with its 2 px gap) is 248.
    expect(viewsThatFit([80, 50, 50, 120], 60, 250, false)).toBe(3);
    expect(viewsThatFit([80, 50, 50, 120], 60, 10, true)).toBe(1);
  });
});
