import { useMemo, useState } from 'react';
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
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
});

const props = (item?: string, section: string | undefined = 'columns'): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: 'board', item, section, go: vi.fn() },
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
function useTestNav(initial: PlaceProps['nav']): PlaceProps['nav'] {
  const [at, setAt] = useState(initial);
  const go = useMemo((): PlaceProps['nav']['go'] => (place, item, replace, section) => {
    initial.go(place, item, replace, section);
    setAt((current) => ({ ...current, place, item, section }));
  }, [initial]);
  return { ...at, go };
}
function Project({ p }: { p: PlaceProps }) {
  const nav = useTestNav(p.nav);
  return <><aside><Second {...p} nav={nav} /></aside><main><Main {...p} nav={nav} /></main></>;
}
const draw = (p: PlaceProps, opts: { team?: TeamSource; more?: boolean } = {}) => act(() => root.render(
  <ProjectGitHubContext.Provider value={opts.more ? github : undefined}>
    <BoardReviewSwitchContext.Provider value={opts.more ? {} : undefined}>
      <TeamContext.Provider value={opts.team}><Project p={p} /></TeamContext.Provider>
    </BoardReviewSwitchContext.Provider>
  </ProjectGitHubContext.Provider>));
const tabs = () => host.querySelector('main .kit-tabs');
const tab = (name: string) => [...host.querySelectorAll<HTMLElement>('main .kit-tabs [data-project-view]')].find((b) => b.textContent?.startsWith(name));
const current = () => [...host.querySelectorAll<HTMLElement>('main .kit-tabs [aria-current="page"]')].map((b) => b.getAttribute('data-project-view'));
const order = () => [...host.querySelectorAll<HTMLElement>('main .kit-tabs [data-project-view]')].map((b) => b.getAttribute('data-project-view'));

describe('the shown project\'s tabs under its head (ADR-0024 Amendment C, S4)', () => {
  it('has Overview, Tasks, Workspaces and Changes under the head, opens Workspaces in place of the columns, and goes back from Tasks', () => {
    const p = props('demo-login');
    draw(p);
    expect(tabs()).not.toBeNull();
    expect(tabs()?.previousElementSibling?.querySelector('.shell-main__title')?.textContent).toBe('login-fix');
    expect(order()).toEqual(['overview', 'columns', 'workspaces', 'changes']);
    expect(current()).toEqual(['columns']);
    expect(tab(t('projects-tab-team'))).toBeUndefined();
    act(() => { tab(t('projects-tab-workspaces'))?.click(); });
    expect(p.nav.go).toHaveBeenCalledWith('board', 'demo-login', false, 'workspaces');
    expect(current()).toEqual(['workspaces']);
    expect(host.querySelector('main')?.textContent).toContain(t('board-project-folders', { count: 2 }));
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main .shell-main__title')?.textContent).toBe('login-fix');
    act(() => { tab(t('projects-tab-tasks'))?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).not.toBeNull();
  });

  it('opens a project on its Overview, with what needs the person first', () => {
    draw(props('demo-login', 'overview'));
    expect(current()).toEqual(['overview']);
    const tiles = [...host.querySelectorAll('main [data-project-overview] .kit-stat')].map((x) => x.querySelector('.kit-stat__label')?.textContent);
    expect(tiles).toEqual([t('attention-title'), t('board-col-review')]);
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
  });

  it('opens the project\'s Overview from its row, and Tasks from the Overview', () => {
    draw(props('demo-login'));
    act(() => { tab(t('projects-tab-workspaces'))?.click(); });
    const project = [...host.querySelectorAll<HTMLButtonElement>('aside button')].find((b) => b.textContent?.startsWith('login-fix'));
    act(() => { project?.click(); });
    expect(current()).toEqual(['overview']);
  });

  it('has Team where the team is offered, and opens it', () => {
    draw(props('demo-login'), { team: source(new Map([[teamKey('demo-login', undefined), team]])) });
    expect(order()).toEqual(['overview', 'columns', 'team', 'workspaces', 'changes']);
    act(() => { tab(t('projects-tab-team'))?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main [data-project-team]')).not.toBeNull();
  });

  it('keeps GitHub and the project\'s settings in the row, settings last, with its Applies to line', () => {
    draw(props('demo-login'), { more: true });
    expect(order()).toEqual(['overview', 'columns', 'workspaces', 'changes', 'github', 'settings']);
    expect(host.querySelector('main [data-project-views-more]')).toBeNull();
    act(() => { tab(t('projects-tab-settings'))?.click(); });
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
    expect(host.querySelector('main')?.textContent).toContain(t('board-review-label'));
    expect(host.querySelector('main [data-applies-to]')?.textContent).toContain('login-fix');
    expect(current()).toEqual(['settings']);
  });

  it('opens a linked tab as soon as its project data makes it available', () => {
    const p = props('demo-login', 'settings');
    draw(p);
    expect(tab(t('projects-tab-settings'))).toBeUndefined();
    expect(current()).toEqual(['overview']);
    expect(host.querySelector('main [data-project-overview]')).not.toBeNull();
    draw(p, { more: true });
    expect(current()).toEqual(['settings']);
    expect(p.nav.go).not.toHaveBeenCalled();
  });

  it('puts Changes in the project, scoped to it, with its count', () => {
    const p = props('demo-login');
    const mine = demoAgents.filter((a) => a.projectId === 'demo-login').slice(0, 1).map((a) => ({ ...a, filesChanged: 3 }));
    draw({ ...p, state: { ...p.state, changed: mine } });
    expect(tab(t('ide-tab-changes'))?.textContent).toContain(String(mine.length));
    act(() => { tab(t('ide-tab-changes'))?.click(); });
    expect(current()).toEqual(['changes']);
    expect(host.querySelector('main [data-board-lanes]')).toBeNull();
  });

  it('leaves the second area to the projects, and gives All projects Tasks and Changes only', () => {
    draw(props('demo-login'));
    expect(host.querySelector('aside')?.textContent).not.toContain(t('projects-tab-workspaces'));
    act(() => root.unmount());
    root = createRoot(host);
    draw(props(ALL_BOARDS));
    expect(order()).toEqual(['columns', 'changes']);
    act(() => { tab(t('ide-tab-changes'))?.click(); });
    expect(current()).toEqual(['changes']);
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
