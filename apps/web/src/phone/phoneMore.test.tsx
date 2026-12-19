// @vitest-environment jsdom
// t-4421 (UI round 5, R5-4; the round 4 close audit's gap 5, frame `phoneMore`): the phone's More is a page of its own, not a sheet over
// the bar. It lists the places that do not fit the bottom bar in the icon bar's order, each with its live fact: Team chat (how many
// unread), Changes (how many files), Usage (the fullest plan), Machines (how many online), then Office and Settings; Start and
// Preview after them, Lock last. Search is not there a second time (the top bar has it, t-4361). Changes is a screen of its own.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { QuotaProvider } from '../components/Quota';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { QuotaObs } from '../net/quota';
import type { MachineModel } from '../net/view';
import { PhoneDetails, PhoneHome } from './Phone';
import { phoneScreen } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const NOW = 1_800_000_000_000;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); window.location.hash = ''; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); window.location.hash = ''; });

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: '', machine: 'laptop', machineId: 'n1', workspace: id, workspaceRef: { node: 'n1', id }, project: 'shop', state: 'working', preview: '', ...over });
// Two agents in one shared folder count its files once; a folder without changes counts none.
const fleet = [
  agent('a', { workspace: 'shared', workspaceRef: { node: 'n1', id: 'shared' }, shared: true, filesChanged: 4, unreadMessages: 3 }),
  agent('b', { workspace: 'shared', workspaceRef: { node: 'n1', id: 'shared' }, shared: true, filesChanged: 4 }),
  agent('c', { filesChanged: 6, unreadMessages: 2 }),
  agent('d'),
];
const machines = [
  { id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 4, lastSeenMs: 0 },
  { id: 'n2', name: 'vps', os: 'linux', online: false, agentsRunning: 0, lastSeenMs: 0 },
] as MachineModel[];
const obs = (machineId: string, usedPercent: number): QuotaObs =>
  ({ machineId, tool: 'codex', window: 'five_hour', usedPercent, resetsAtMs: NOW + 3_600_000, observedAtMs: NOW - 60_000 });
const draw = (o: readonly QuotaObs[] = [], extra: { onLock?: () => void; onStart?: () => void; onPreview?: () => void } = { onLock: () => undefined, onStart: () => undefined }) =>
  act(() => root.render(<QuotaProvider obs={o} machines={new Map([['n1', 'laptop']])} fixedNow={NOW}>
    <PhoneHome view="more" agents={fleet} machines={machines} approvals={[]} link="live" onOpen={() => undefined} onCommand={() => undefined} {...extra} />
  </QuotaProvider>));
const rows = () => [...host.querySelectorAll('[data-phone-more] [data-more-row]')] as HTMLElement[];
const bar = () => host.querySelector('nav.phone__bottom') as HTMLElement;

describe("the phone's More", () => {
  it('has an address of its own, and Changes has a screen', () => {
    expect(phoneScreen('#/more')).toEqual({ kind: 'more' });
    expect(phoneScreen('#/changes')).toEqual({ kind: 'details', tab: 'changes' });
  });

  it('is the last tab of the bottom bar, a link marked while its page shows', () => {
    draw();
    const more = bar().querySelector('[data-phone-tab="more"]') as HTMLAnchorElement;
    expect(more.getAttribute('href')).toBe('#/more');
    expect(more.getAttribute('aria-current')).toBe('page');
    expect(bar().querySelector('[aria-haspopup="menu"]')).toBeNull();
    expect(host.querySelector('h1')?.textContent).toBe('More');
  });

  it("lists the frame's places in the icon bar's order with their live facts, then Start, then Lock; no second Search", () => {
    draw([obs('n1', 84)], { onLock: () => undefined, onStart: () => undefined, onPreview: () => undefined });
    expect(rows().map((r) => r.querySelector('b')?.textContent)).toEqual(['Team chat', 'Changes', 'Clipboard', 'Usage', 'Machines', 'Map', 'Settings', 'Start an agent', 'Preview', 'Lock']);
    const fact = (name: string) => rows().find((r) => r.querySelector('b')?.textContent === name)?.querySelector('[data-more-fact]')?.textContent;
    expect(fact('Team chat')).toBe('5 unread');
    // The shared folder's 4 files once, and the other folder's 6.
    expect(fact('Changes')).toBe('10 files changed');
    expect(fact('Usage')).toBe('laptop 84 %');
    expect(fact('Machines')).toBe('1 of 2 machines online');
    expect(host.querySelector('[data-phone-more]')?.textContent).not.toContain('Search');
    const href = (name: string) => rows().find((r) => r.querySelector('b')?.textContent === name)?.getAttribute('href');
    expect(['Team chat', 'Changes', 'Clipboard', 'Usage', 'Machines', 'Map', 'Settings'].map(href)).toEqual(['#/messages', '#/changes', '#/clipboard', '#/usage', '#/machines', '#/office', '#/device']);
  });

  it('says no fact where there is none: nothing unread, nothing changed, no plan reported', () => {
    act(() => root.render(<QuotaProvider obs={[]} machines={new Map()} fixedNow={NOW}>
      <PhoneHome view="more" agents={[agent('d')]} machines={machines} approvals={[]} link="live" onOpen={() => undefined} />
    </QuotaProvider>));
    expect(rows().map((r) => r.querySelector('b')?.textContent)).toEqual(['Team chat', 'Changes', 'Clipboard', 'Usage', 'Machines', 'Map', 'Settings']);
    expect(rows().slice(0, 4).map((r) => r.querySelector('[data-more-fact]'))).toEqual([null, null, null, null]);
  });

  it('names the fullest plan even under 80 %, and leaves out a plan whose machines are all offline', () => {
    draw([obs('n1', 40), obs('n2', 99)]);
    expect(rows()[3]?.querySelector('[data-more-fact]')?.textContent).toBe('laptop 40 %');
  });

  it('Lock and Start are buttons that run their action', () => {
    const onLock = vi.fn();
    const onStart = vi.fn();
    draw([], { onLock, onStart });
    const button = (name: string) => rows().find((r) => r.querySelector('b')?.textContent === name) as HTMLButtonElement;
    act(() => { button('Start an agent').click(); });
    act(() => { button('Lock').click(); });
    expect(onStart).toHaveBeenCalledTimes(1);
    expect(onLock).toHaveBeenCalledTimes(1);
  });
});

describe("the phone's Changes", () => {
  it('lists each folder with changes once, with its count', () => {
    act(() => root.render(<PhoneDetails tab="changes" agents={fleet} machines={machines} boards={[]} messages={[]} onOpen={() => undefined} onBack={() => undefined} />));
    expect(host.querySelector('h1')?.textContent).toBe('Changes');
    const tags = [...host.querySelectorAll('.kit-tag')].map((x) => x.textContent);
    expect(tags).toEqual(['6 files changed', '4 files changed']);
  });
});
