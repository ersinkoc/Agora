// @vitest-environment jsdom
// t-3977 (docs/ux/shell-chrome.md "Status bar"): the status bar says what the fleet is doing now, each fact a way in with a name that
// says it in words: the machines, the agents working, those that need you and Team chat's unread, then (at the right) a place's own
// fact such as a plan near its limit.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { resetInstalls, startInstall } from '../net/installing';
import { demoAgents, demoApprovals, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import type { AgentTileModel } from '../model';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { Place, PlaceId } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); resetInstalls(); });

const fleet: AgentTileModel[] = [
  ...demoAgents.slice(0, 3).map((a) => ({ ...a, state: 'working' as const, closed: false })),
  { ...(demoAgents[0] as AgentTileModel), id: 'gone', state: 'working', closed: true },
  { ...(demoAgents[0] as AgentTileModel), id: 'calm', state: 'idle' },
];
const state = (over: Partial<PanelState> = {}): PanelState => ({
  fleet, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: [], projects: [],
  now: 0, link: 'live', ...over,
});
const places = (needs: number, unread: number): Place[] => PLACES.map((p) => p.id === 'home' ? { ...p, useCount: undefined, count: () => needs }
  : p.id === 'chat' ? { ...p, useCount: undefined, count: () => unread } : p);
const draw = (needs: number, unread: number, s = state()) => {
  const went: PlaceId[] = [];
  act(() => root.render(<Shell places={places(needs, unread)} props={{ state: s, sources: {}, actions: {} as HostActions, host: { workspace: () => null, panel: () => null, agentList: () => null }, nav: { place: 'home', go: (p) => { went.push(p); } } }} start={null} end={null} />));
  const bar = host.querySelector('footer.shell-status') as HTMLElement;
  return { bar, went, fact: (name: RegExp) => [...bar.querySelectorAll('button')].find((b) => name.test(b.getAttribute('aria-description') ?? '')) };
};

describe('the status bar\'s live facts (t-3977)', () => {
  it('counts the agents working (a closed one is not), those that need you and the unread, each a way to its place', () => {
    const { bar, went, fact } = draw(2, 8);
    const working = fact(/^3 agents working$/);
    const needs = fact(/^2 agents need you$/);
    const unread = fact(/^8 unread messages in Team chat$/);
    // The visible words name each button. The longer explanation stays available separately.
    for (const button of [working, needs, unread]) expect(button?.hasAttribute('aria-label')).toBe(false);
    expect(working?.textContent).toBe('3 working');
    expect(needs?.textContent).toBe('2 need you');
    expect(unread?.textContent).toBe('8 unread');
    // In that order, after the machines.
    const labels = [...bar.querySelectorAll('button')].map((b) => b.textContent);
    expect(labels.indexOf('3 working')).toBeLessThan(labels.indexOf('2 need you'));
    expect(labels.indexOf('2 need you')).toBeLessThan(labels.indexOf('8 unread'));
    // Home, drawn here, first chooses what it opens on (t-11053); only the clicks count below.
    went.splice(0);
    act(() => working?.click());
    act(() => needs?.click());
    act(() => unread?.click());
    expect(went).toEqual(['agents', 'home', 'chat']);
  });

  it('leaves a fact out while it is zero, and the needs fact in the needs colour', () => {
    const { bar, fact } = draw(0, 0, state({ fleet: fleet.filter((a) => a.state !== 'working') }));
    expect(fact(/working/)).toBeUndefined();
    expect(fact(/need you/)).toBeUndefined();
    expect(fact(/unread/)).toBeUndefined();
    expect(bar.querySelectorAll('button').length).toBeGreaterThan(0); // the machines stay
    const again = draw(1, 0);
    expect(again.fact(/^1 agent needs you$/)?.className).toContain('shell-status__needs');
  });

  it('puts the work in progress with the live facts at the left, before the places\' own facts (t-3845 2b)', () => {
    startInstall({ node: 'laptop', installId: 'i1', name: 'Claude Code', startedMs: 0 });
    const { bar } = draw(0, 8);
    const text = t('shell-work-install', { name: 'Claude Code', machine: 'Laptop' });
    const work = [...bar.querySelectorAll('button')].find((b) => b.textContent === text);
    const gap = bar.querySelector('.shell-status__gap');
    expect(work).toBeDefined();
    expect(gap).not.toBeNull();
    // After the unread fact, before the gap that pushes the places' facts to the right.
    const unread = [...bar.querySelectorAll('button')].find((b) => b.textContent === '8 unread') as HTMLElement;
    expect(unread.compareDocumentPosition(work as HTMLElement) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect((work as HTMLElement).compareDocumentPosition(gap as Element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('says beside the agents working those whose machine is away (F518767)', () => {
    const away = (n: number) => state({ fleet: fleet.map((a, at) => (at < n ? { ...a, away: true } : a)) });
    expect(draw(0, 0, away(1)).fact(/^2 agents working, 1 on a machine that is away$/)?.textContent).toBe('2 working · 1 away');
    expect(draw(0, 0, away(3)).fact(/^3 agents on a machine that is away$/)?.textContent).toBe('3 away');
  });
});
