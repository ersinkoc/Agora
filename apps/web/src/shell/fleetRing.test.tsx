// @vitest-environment jsdom
// t-17929: how many agents work and stand idle, at a glance: a ring above Health, its counts in words, and the agents in the second area.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoMachines } from '../fixtures';
import type { AgentTileModel } from '../model';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { BoardModel, MachineModel } from '../net/view';
import { setLanguage } from '../i18n';
import type { PlaceId, PlaceProps } from './place';
import { PLACES } from './places';
import { Shell } from './Shell';
import { requestFleetSide } from '../layout/requests';
import { fleetArcs } from './FleetRing';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.body.appendChild(document.createElement('div')); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const NOW = 1_800_000_000_000;
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id, name: id, accent: '#fff', kind: 'claude', machine: 'laptop', machineId: 'laptop', workspace: 'w',
  project: 'shop', projectId: 'p-shop', state: 'working', preview: '', ...over });
const FLEET = [agent('w1'), agent('w2', { project: 'web', projectId: 'p-web' }), agent('i-new', { state: 'idle', since: NOW - 60_000 }),
  agent('i-old', { state: 'finished', since: NOW - 3_600_000, machine: 'build', project: 'web', projectId: 'p-web' }), agent('ask', { state: 'needs-you', since: NOW - 5_000 }),
  agent('gone', { away: true }), agent('ended', { state: 'finished', closed: true }), agent('sh', { state: 'idle', kind: 'shell' })];
const BOARDS = [{ projectId: 'p-shop', project: 'shop', folders: [], leases: [], tasks: [{ id: 'p-shop:t-1', taskId: 't-1', title: 'Sort the labels', status: 'done', owner: 'i-new', ownerId: 'i-new' }] }] as unknown as BoardModel[];
const draw = (o: { fleet?: AgentTileModel[]; place?: PlaceId; item?: string; go?: (p: PlaceId, item?: string) => void; side?: boolean; onSide?: (v: boolean) => void; link?: PanelState['link'] } = {}) => {
  const state: PanelState = { fleet: o.fleet ?? FLEET, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: [], boards: BOARDS, projects: [], now: NOW, link: o.link ?? 'live' } as unknown as PanelState;
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: o.place ?? 'agents', item: o.item, go: o.go ?? (() => {}) },
    host: { workspace: () => <p data-work="">work</p>, panel: () => null, agentList: () => <p data-agent-list="">agents</p> } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} side={o.side ?? true} onSide={o.onSide ?? (() => {})} />));
};
const ring = () => host.querySelector<HTMLButtonElement>('.fleet-ring')!;
const numbers = () => [...ring().querySelectorAll('.fleet-ring__counts b')].map((b) => b.textContent);
const side = () => host.querySelector('[data-fleet-side]');
const rows = (group: string) => [...host.querySelectorAll(`[data-health-group="fleet-${group}"] [data-fleet-row]`)].map((r) => r.getAttribute('data-fleet-row'));
const click = (el: Element | null | undefined) => act(() => { (el as HTMLElement).click(); });

describe('the ring of agents', () => {
  it('stands right above Health, with how many work and stand idle under it and every count in words', () => {
    draw();
    expect(ring().nextElementSibling?.classList.contains('machine-health')).toBe(true);
    expect(numbers()).toEqual(['2', '2']);
    expect([...ring().querySelectorAll('.fleet-ring__counts > span')].map((s) => s.getAttribute('title'))).toEqual(['2 working', '2 idle']);
    expect([...ring().querySelectorAll('.fleet-ring__counts em')].map((s) => s.textContent)).toEqual(['2 working', '2 idle']);
    expect(ring().getAttribute('aria-label')).toBe('2 working, 2 idle, 1 needs you, 1 away');
    // What a press opens is said before it is pressed.
    expect(ring().title).toBe(`${ring().getAttribute('aria-label')}\nOpens the list of agents, idle ones first`);
    expect(ring().getAttribute('aria-description')).toBe('Opens the list of agents, idle ones first');
    expect([...ring().querySelectorAll('circle[data-part]')].map((p) => p.getAttribute('data-part'))).toEqual(['working', 'idle', 'waiting']);
    draw({ fleet: Array.from({ length: 120 }, (_, i) => agent(`m${i}`)) });
    expect(numbers()).toEqual(['99+', '0']);
  });

  it('says the same number of working agents as the status bar', () => {
    draw();
    expect(host.querySelector('.shell-status')?.textContent).toContain('2 working');
  });

  it('is not there without running agents, and shows no number it does not know', () => {
    draw({ fleet: [agent('e', { closed: true, state: 'finished' })] });
    expect(ring()).toBeNull();
    draw({ fleet: [agent('g', { away: true, state: 'idle' })] });
    expect(numbers()).toEqual(['–', '–']);
    expect(ring().getAttribute('aria-label')).toBe('1 away');
  });

  it('says that the counts are the last known ones while the link is lost', () => {
    draw({ link: 'offline' });
    expect(ring().getAttribute('aria-label')).toBe('Not connected, last known: 2 working, 2 idle, 1 needs you, 1 away');
    click(ring());
    expect(host.querySelector('[data-fleet-stale]')).not.toBeNull();
  });

  it('fills the circle with its parts, a small one still long enough to see', () => {
    const arcs = fleetArcs({ working: 98, idle: 1, waiting: 1, away: 0 });
    expect(arcs.every((a) => a.length >= 5)).toBe(true);
    const last = arcs[arcs.length - 1]!;
    expect(last.at + last.length).toBeLessThanOrEqual(2 * Math.PI * 12);
    expect(fleetArcs({ working: 0, idle: 4, waiting: 0, away: 0 })).toHaveLength(1);
  });
});

describe('its second area', () => {
  it('lists the idle first, the longest idle at the top, with machine, project, time and last task, and opens an agent', () => {
    const go = vi.fn();
    draw({ go });
    const main = host.querySelector('main');
    click(ring());
    expect(host.querySelector('main')).toBe(main);
    expect([...host.querySelectorAll('[data-health-group]')].map((g) => g.getAttribute('data-health-group'))).toEqual(['fleet-idle', 'fleet-waiting', 'fleet-working', 'fleet-away']);
    expect(rows('idle')).toEqual(['i-old', 'i-new']);
    expect(rows('away')).toEqual([]);
    const text = host.querySelector('[data-fleet-row="i-new"]')?.textContent ?? '';
    for (const words of ['laptop', 'shop', '1 min', 'Last task: Sort the labels']) expect(text).toContain(words);
    click(host.querySelector('[data-fleet-row="i-old"]'));
    expect(go).toHaveBeenCalledWith('agents', 'i-old');
  });

  it('offers the open project alone only where one is open', () => {
    draw();
    click(ring());
    expect(host.querySelector('[data-fleet-which]')).toBeNull();
    draw({ item: 'w2' });
    expect(host.querySelector('[data-fleet-which]')?.textContent).toContain('web');
    click([...host.querySelectorAll('[data-fleet-which] [role=radio]')][1]);
    expect(rows('idle')).toEqual(['i-old']);
    expect(rows('working')).toEqual(['w2']);
  });

  it('takes turns with Health and gives the area back to the place', () => {
    draw();
    click(ring());
    expect(ring().getAttribute('aria-pressed')).toBe('true');
    click(host.querySelector('.machine-health'));
    expect(side()).toBeNull();
    expect(host.querySelector('[data-machine-health-side]')).not.toBeNull();
    click(ring());
    expect(host.querySelector('[data-machine-health-side]')).toBeNull();
    click(ring());
    expect(side()).toBeNull();
    expect(host.querySelector('[data-agent-list]')?.closest('aside')?.hidden).toBe(false);
  });

  it('stays while its agents are opened one after the other, and goes with the next place', () => {
    draw({ place: 'home' });
    click(ring());
    click(host.querySelector('[data-fleet-row="i-old"]'));
    draw({ place: 'agents', item: 'i-old' });
    expect(side()).not.toBeNull();
    click(host.querySelector('[data-fleet-row="i-new"]'));
    draw({ place: 'agents', item: 'i-new' });
    expect(side()).not.toBeNull();
    draw({ place: 'home' });
    expect(side()).toBeNull();
    draw({ place: 'agents' });
    expect(side()).toBeNull();
  });

  it('opens a folded area', () => {
    const onSide = vi.fn();
    draw({ side: false, onSide });
    click(ring());
    expect(onSide).toHaveBeenCalledWith(true);
  });

  it('is opened by a request from outside, also one made before the shell was drawn, and a second one leaves it open', () => {
    requestFleetSide();
    draw();
    expect(side()).not.toBeNull();
    act(() => requestFleetSide());
    expect(side()).not.toBeNull();
    const onSide = vi.fn();
    draw({ side: false, onSide });
    act(() => requestFleetSide());
    expect(onSide).toHaveBeenCalledWith(true);
  });

  it('says that nobody is idle', () => {
    draw({ fleet: [agent('w1')] });
    expect(numbers()).toEqual(['1', '0']);
    click(ring());
    expect(host.querySelector('[data-fleet-none-idle]')?.textContent).toBe('No agent is idle.');
  });
});
