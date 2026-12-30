import { QuotaProvider } from '../components/Quota';
// @vitest-environment jsdom
// t-5483 (t-5390's offline shots): while the window's link is not live, nobody knows an agent's state now; the agents keep running on
// their machines. So no age says "for how long" as if it were live: the Agents list row says its state alone ("Idle", not "Idle · 7
// sec"), the pane header drops its running time and a chat pane's state pill its "· 3 min". Keyed on "not live", so a retry's flips
// between connecting and offline never make an age blink. Back live, every age returns at once.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';
import { AgentTile } from '../components/AgentTile';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const NOW = new Date(2026, 11, 9, 21, 0).getTime();
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `shell · ${id}`, accent: 'var(--agent-teal)', kind: 'shell', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '',
    terminal: true, since: NOW - 7_000, startedMs: NOW - 4 * 60_000, ...over });

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
});

const draw = (link: 'live' | 'offline' | 'connecting', agents: AgentTileModel[]) => act(() => root.render(<QuotaProvider obs={[]} machines={new Map()} fixedNow={NOW}><Console agents={agents} machines={[]} approvals={[]}
  messages={[]} terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} /></QuotaProvider>));
const words = () => host.querySelector<HTMLElement>('aside.shell-side [data-agent-state-words]')?.textContent;
const runningTime = () => document.querySelector('[data-conversation-line]');
const openUsage = () => act(() => host.querySelector<HTMLButtonElement>('main [data-head-usage]')!.click());

describe('ages while the link is not live (t-5483)', () => {
  it('the Agents list row says its state alone, and usage has no running time; back live both return', () => {
    const a = [agent('n1/a')];
    draw('live', a);
    openUsage();
    expect(words()).toBe('Idle · 7 sec');
    expect(runningTime()?.textContent).toContain('4 min');
    draw('offline', a);
    expect(words()).toBe('Idle');
    expect(runningTime()).toBeNull();
    // A retry flips the link between connecting and offline: no age comes back in between.
    for (const link of ['connecting', 'offline', 'connecting'] as const) {
      draw(link, a);
      expect(words()).toBe('Idle');
      expect(runningTime()).toBeNull();
    }
    vi.setSystemTime(NOW + 60_000);
    draw('live', a);
    expect(words()).toBe('Idle · 1 min');
    expect(runningTime()?.textContent).toContain('4 min');
  });

  it('a chat agent\'s state pill drops its "· N min" while not live', () => {
    const a = [agent('n1/c', { terminal: false, state: 'working', startedMs: NOW - 3 * 60_000 })];
    const pill = () => host.querySelector<HTMLElement>('main [data-pane-who-state]')?.textContent;
    draw('live', a);
    openUsage();
    expect(pill()).toBe('Working');
    expect(runningTime()?.textContent).toContain('3 min');
    draw('offline', a);
    expect(pill()).toBe('Working');
    expect(runningTime()).toBeNull();
    draw('live', a);
    expect(runningTime()?.textContent).toContain('3 min');
  });
});

describe('a tile\'s age while the link is not live (t-5483)', () => {
  const tile = (a: AgentTileModel, stale: boolean) => act(() => root.render(<AgentTile agent={a} context={{ group: 'machine', now: NOW, stale }} />));
  it('a running agent\'s "for how long" goes; an ended agent keeps when it ended, a past fact', () => {
    tile(agent('n1/a'), false);
    expect(host.querySelector('.tile__when')?.textContent).toBe('7 s');
    tile(agent('n1/a'), true);
    expect(host.querySelector('.tile__when')).toBeNull();
    const ended = agent('n1/e', { closed: true, endedMs: NOW - 5 * 60_000 });
    tile(ended, true);
    expect(host.querySelector('.tile__when')?.textContent).toBe('Ended 5 minutes ago');
  });
});
