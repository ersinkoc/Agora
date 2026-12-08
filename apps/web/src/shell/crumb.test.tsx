// @vitest-environment jsdom
// t-3845, the UI polish audit's first item: the header reads "place › second-area choice › item", every part but the last a link.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoStartApproval } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES, agentsTrail } from './places';
import { machinesPlace } from './MachinesPlace';
import { planLabel, usagePlace } from './places/usage';
import { Shell } from './Shell';
import type { PlaceProps, ShellHost } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [],
  now: 0, link: 'live',
});
const amber = demoAgents.find((a) => a.id === 'a1');
const props = (place: PlaceProps['nav']['place'], item: string | undefined, project: ShellHost['project'], go = vi.fn()): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place, item, go },
  host: { workspace: () => null, panel: () => null, agentList: () => null, project },
});
const crumbs = () => [...host.querySelectorAll('.shell-crumb > *')].map((el) => el.textContent);

describe('the Agents trail', () => {
  it('names the chosen agent its project, then the agent', () => {
    const choose = vi.fn();
    const trail = agentsTrail(props('agents', 'a1', { id: '', choose }));
    expect(trail.map((c) => c.label)).toEqual(['login-fix', 'claude · amber']);
    trail[0]?.go?.();
    expect(choose).toHaveBeenCalledWith('demo-login');
    expect(trail[1]?.go).toBeUndefined();
  });
  it('names the chosen project alone when no agent is chosen, and nothing for all projects', () => {
    expect(agentsTrail(props('agents', undefined, { id: 'demo-docs', choose: () => {} })).map((c) => c.label)).toEqual(['docs']);
    expect(agentsTrail(props('agents', undefined, { id: '', choose: () => {} }))).toEqual([]);
    expect(agentsTrail(props('agents', undefined, undefined))).toEqual([]);
  });
  it('takes the agent its own project, not the one the list was narrowed to', () => {
    expect(agentsTrail(props('agents', 'a3', { id: 'demo-login', choose: () => {} })).map((c) => c.label)).toEqual(['docs', 'claude · violet']);
  });
});

describe('the header breadcrumb', () => {
  it('links the place and the project, and marks the agent as where you are', () => {
    expect(amber).toBeDefined();
    const choose = vi.fn();
    const go = vi.fn();
    act(() => root.render(<Shell places={PLACES} props={props('agents', 'a1', { id: '', choose }, go)} start={null} end={null} />));
    expect(crumbs()).toEqual(['Agents', 'login-fix', 'claude · amber']);
    const parts = host.querySelectorAll('.shell-crumb__part');
    expect(parts[1]?.querySelector('button')).toBeNull();
    expect(parts[1]?.querySelector('[aria-current="location"]')?.textContent).toBe('claude · amber');
    act(() => parts[0]?.querySelector('button')?.click());
    expect(choose).toHaveBeenCalledWith('demo-login');
    act(() => (host.querySelector('button.shell-crumb__place') as HTMLButtonElement).click());
    expect(choose).toHaveBeenLastCalledWith('');
    expect(go).toHaveBeenCalledWith('agents');
  });
  it('marks a name no longer than its floor as short (mac/agent-67): 8 letters for a project, 6 for the item', () => {
    act(() => root.render(<Shell places={PLACES} props={props('agents', 'a3', { id: '', choose: () => {} })} start={null} end={null} />));
    expect(crumbs()).toEqual(['Agents', 'docs', 'claude · violet']);
    let parts = host.querySelectorAll('.shell-crumb__part');
    expect(parts[0]?.classList.contains('shell-crumb__part--short')).toBe(true);
    expect(parts[1]?.classList.contains('shell-crumb__part--short')).toBe(false);
    act(() => root.render(<Shell places={PLACES} props={props('agents', 'a1', { id: '', choose: () => {} })} start={null} end={null} />));
    parts = host.querySelectorAll('.shell-crumb__part');
    expect(parts[0]?.classList.contains('shell-crumb__part--short')).toBe(false);
  });
  it('draws a place with nothing chosen as plain text where you are', () => {
    act(() => root.render(<Shell places={PLACES} props={props('agents', undefined, { id: '', choose: () => {} })} start={null} end={null} />));
    expect(crumbs()).toEqual(['Agents']);
    expect(host.querySelector('button.shell-crumb__place')).toBeNull();
    expect(host.querySelector('.shell-crumb__place')?.getAttribute('aria-current')).toBe('location');
  });
  it('names the chosen machine and the chosen plan', () => {
    act(() => root.render(<Shell places={PLACES} props={props('machines', 'build', undefined)} start={null} end={null} />));
    expect(crumbs()).toEqual(['Machines', 'Build server']);
    expect(machinesPlace.itemLabel?.(state(), 'gone')).toBeUndefined();
    expect(usagePlace.itemLabel?.(state(), 'plan:group:claude:team-max')).toBe('team-max');
    expect(usagePlace.itemLabel?.(state(), 'project:shop-api')).toBe('shop-api');
  });
});

// t-4268 (the t-4232 gap audit, item 11): the crumb goes past the place outside Agents, to what the main area shows.
describe('the crumb past the place', () => {
  const draw = (place: PlaceProps['nav']['place'], item: string | undefined, more: Partial<PanelState> = {}) => {
    const p = props(place, item, undefined);
    act(() => root.render(<Shell places={PLACES} props={{ ...p, state: { ...p.state, ...more } }} start={null} end={null} />));
  };
  it('names a chosen request by its ask, as its card does', () => {
    draw('needs', 'demo/2', { approvals: [demoStartApproval] as unknown as PanelState['approvals'] });
    expect(crumbs()).toEqual(['Needs you', 'claude · amber wants to start another agent']);
  });
  it('names the chosen project in Changes, and the projectless group by its words', () => {
    const changed = demoAgents.filter((a) => a.projectId === 'demo-login').slice(0, 1);
    draw('changes', 'demo-login', { changed });
    expect(crumbs()).toEqual(['Changes', 'login-fix']);
    draw('changes', '', { changed: [{ ...demoAgents[0]!, projectId: undefined, project: undefined }] });
    expect(crumbs()).toEqual(['Changes', 'No project']);
  });
  it('names the Settings section the main area shows, also the first one when none was chosen', () => {
    draw('settings', undefined);
    expect(crumbs()).toHaveLength(2);
    expect(crumbs()[0]).toBe('Settings');
    expect(host.querySelector('.shell-crumb__part--here')?.textContent).toBe(host.querySelector('.shell-side [aria-current]')?.textContent);
  });
});

describe('a plan its name', () => {
  it('names a group plan by its group and a machine plan by its machine, else by its tool', () => {
    expect(planLabel(state(), 'group:claude:team-max')).toBe('team-max');
    expect(planLabel(state(), 'machine:codex:laptop')).toBe('Laptop');
    expect(planLabel(state(), 'machine:codex:gone')).toBe('codex');
    expect(planLabel(state(), 'odd')).toBeUndefined();
  });
});
