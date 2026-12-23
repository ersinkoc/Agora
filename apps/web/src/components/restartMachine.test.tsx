// @vitest-environment jsdom
// ADR-0019 Amendment D (t-6297 D5): the restart dialog says what happens to the machine's agents, sends only on Restart, follows the
// machine away and back (a newer link), and says a refusal in words, with the wait the machine asked for.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError } from '../net/live';
import { NODE_BACK_WITHIN_MS, NODE_RESTART_CAPABILITY, RESTART_BACK_WITHIN_MS, restartable } from '../net/nodeRestart';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { machineMoreItems } from './NetworkView';
import { RestartMachine, restartStage } from './RestartMachine';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machine: MachineModel = { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: 0, linkGen: 4, capabilities: [NODE_RESTART_CAPABILITY] };
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === text);
const text = () => document.querySelector('[data-restart-machine]')?.textContent ?? '';

it('says the agents keep running, then sends once and follows the machine away and back', async () => {
  const sent: string[] = [];
  const render = (m: MachineModel) => act(() => root.render(<RestartMachine machine={m} onRestart={async (id) => { sent.push(id); }} onClose={() => {}} />));
  render(machine);
  expect(text()).toContain(t('machine-restart-agents-kept', { count: 2 }));
  expect(sent).toEqual([]);
  await act(async () => { button('Restart')?.click(); });
  expect(sent).toEqual(['laptop']);
  expect(button('Restart')).toBeUndefined();
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('waiting');
  render({ ...machine, online: false });
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('waiting');
  render({ ...machine, linkGen: 5 });
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('back');
  expect(text()).toContain(t('machine-restart-back'));
});

it('says a confined agent stops and the others keep running (F2662)', () => {
  const agents = [{ id: 'a1', name: 'claude · a1', accent: '', machine: 'Laptop', machineId: 'laptop', workspace: 'w', state: 'working', confinement: 'worktree' }] as AgentTileModel[];
  act(() => root.render(<RestartMachine machine={machine} agents={agents} onRestart={async () => {}} onClose={() => {}} />));
  expect(document.querySelector('[data-restart-agents]')?.textContent)
    .toBe(`${t('machine-restart-agents-confined-stop', { count: 1 })} ${t('machine-restart-agents-others-kept', { count: 1 })}`);
  expect(text()).not.toContain(t('machine-restart-agents-kept', { count: 2 }));
});

it('says the agents stop on Windows, and a refusal with the wait the machine asked for', async () => {
  act(() => root.render(<RestartMachine machine={{ ...machine, os: 'windows', agentsRunning: 1 }}
    onRestart={async () => { throw new CommandError('node.restart_too_soon', { retry_after_s: '75' }); }} onClose={() => {}} />));
  expect(text()).toContain(t('machine-restart-agents-windows', { count: 1 }));
  await act(async () => { button('Restart')?.click(); });
  expect(text()).toContain(t('machine-restart-err-too-soon-in', { seconds: 75 }));
  expect(button('Restart')).toBeDefined();
});

it('tells a link lost after the restart was sent from a window that was not connected (t-13602, agent-305)', async () => {
  for (const [unanswered, said, not] of [[true, 'machine-restart-uncertain', 'machine-restart-not-done'], [false, 'machine-restart-not-done', 'machine-restart-uncertain']] as const) {
    act(() => root.render(<p />));
    act(() => root.render(<RestartMachine machine={machine} onRestart={async () => { throw new CommandError('node.offline', {}, unanswered); }} onClose={() => {}} />));
    await act(async () => { button('Restart')?.click(); });
    expect(text(), String(unanswered)).toContain(t(said));
    expect(text(), String(unanswered)).not.toContain(t(not));
  }
});

it('is stale on a machine that no longer takes it', () => {
  act(() => root.render(<RestartMachine machine={{ ...machine, capabilities: [] }} onRestart={async () => {}} onClose={() => {}} />));
  expect(text()).toContain(t('machine-restart-stale'));
  expect(button('Restart')?.disabled).toBe(true);
});

it('says the machine is not back after two minutes, and back once a newer link is up', () => {
  const sent = { gen: 4, atMs: 0, away: false };
  expect(restartStage({ online: true, linkGen: 4 }, sent, 1000)).toBe('waiting');
  expect(restartStage({ online: false, linkGen: 4 }, sent, RESTART_BACK_WITHIN_MS + 1)).toBe('late');
  expect(restartStage({ online: true, linkGen: 5 }, sent, RESTART_BACK_WITHIN_MS + 1)).toBe('back');
  // Seen away, then online again: back, even where the window missed the new link's generation.
  expect(restartStage({ online: true, linkGen: 4 }, { ...sent, away: true }, 1000)).toBe('back');
});

it('on the hub\'s own machine, says it waits for the machine until the new hub lists it again (t-10673)', async () => {
  const hubMachine: MachineModel = { ...machine, hubLocal: true, capabilities: [] };
  const render = (m: MachineModel, linkLive: boolean) =>
    act(() => root.render(<RestartMachine machine={m} hubCanPlainRestart linkLive={linkLive} onRestart={async () => {}} onClose={() => {}} />));
  const stage = () => document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage');
  render(hubMachine, true);
  await act(async () => { button('Restart')?.click(); });
  render({ ...hubMachine, online: false }, false);
  expect(stage()).toBe('waiting');
  // The window's link is back with the new hub, but the machine's node is not connected to it yet: not "back".
  render({ ...hubMachine, online: false }, true);
  expect(stage()).toBe('connecting');
  expect(text()).toContain(t('machine-restart-connecting', { name: '\u2068Laptop\u2069' }));
  expect(text()).not.toContain(t('machine-restart-back'));
  render(hubMachine, true);
  expect(stage()).toBe('back');
});

it('says calmly that the hub\'s machine has not connected again after a minute', () => {
  const m = { online: false, linkGen: 4, hubLocal: true };
  const sent = { gen: 4, atMs: 0, away: true, hubBackAt: 10_000 };
  expect(restartStage(m, sent, 10_000 + NODE_BACK_WITHIN_MS)).toBe('connecting');
  expect(restartStage(m, sent, 10_000 + NODE_BACK_WITHIN_MS + 1)).toBe('connecting-late');
  expect(restartStage({ ...m, online: true }, sent, 10_000 + NODE_BACK_WITHIN_MS + 1)).toBe('back');
  // Before the new hub answers it is the hub restart itself that is waited for.
  expect(restartStage(m, sent, 1000, false)).toBe('waiting');
});

it('after a minute without the hub\'s machine, the dialog says so as news, not as an alarm', async () => {
  vi.useFakeTimers();
  try {
    const hubMachine: MachineModel = { ...machine, hubLocal: true, capabilities: [] };
    const render = (m: MachineModel, linkLive: boolean) =>
      act(() => root.render(<RestartMachine machine={m} hubCanPlainRestart linkLive={linkLive} onRestart={async () => {}} onClose={() => {}} />));
    render(hubMachine, true);
    await act(async () => { button('Restart')?.click(); });
    render({ ...hubMachine, online: false }, false);
    render({ ...hubMachine, online: false }, true);
    act(() => { vi.advanceTimersByTime(NODE_BACK_WITHIN_MS + 6000); });
    expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('connecting-late');
    expect(document.querySelector('[data-restart-stage]')?.getAttribute('role')).toBe('status');
    expect(text()).toContain(t('machine-restart-connecting-late', { name: '\u2068Laptop\u2069' }));
  } finally {
    vi.useRealTimers();
  }
});

it('is in the machine\'s menu only where the window can restart it', () => {
  const labels = (a: Parameters<typeof machineMoreItems>[1]) => machineMoreItems(machine, a).map((i) => i.label);
  expect(labels({})).not.toContain(t('machine-restart-menu'));
  expect(labels({ onRestart: () => {} })).toContain(t('machine-restart-menu'));
});

it('restarts the hub-local machine only under hub.restart.plain.v1, follows the hub link away and back, and shows all refusals', async () => {
  const hubMachine: MachineModel = { ...machine, hubLocal: true, capabilities: [] };
  expect(restartable(hubMachine, false)).toBe(false);
  expect(restartable(hubMachine, true)).toBe(true);

  const render = (linkLive: boolean, onRestart: () => Promise<void>) =>
    act(() => root.render(<RestartMachine machine={hubMachine} hubCanPlainRestart linkLive={linkLive} onRestart={onRestart} onClose={() => {}} />));
  render(true, async () => {});
  expect(text()).toContain(t('machine-restart-explain-hub'));
  expect(text()).toContain(t('machine-restart-agents-kept', { count: 2 }));

  await act(async () => { button('Restart')?.click(); });
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('waiting');
  render(false, async () => {});
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('waiting');
  render(true, async () => {});
  expect(document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage')).toBe('back');

  for (const [code, key] of [
    ['update.busy', 'machine-restart-err-busy'],
    ['protocol.capability_missing', 'machine-restart-err-capability'],
  ] as const) {
    act(() => root.unmount());
    root = createRoot(host);
    render(true, async () => { throw new CommandError(code); });
    await act(async () => { button('Restart')?.click(); });
    expect(text()).toContain(t(key));
  }
});

it('ignores rapid double-click on Restart before re-render (F516923)', () => {
  const onRestart = vi.fn(() => new Promise<void>(() => {}));
  act(() => root.render(<RestartMachine machine={machine} onRestart={onRestart} onClose={() => {}} />));
  const btn = button('Restart') as HTMLButtonElement;
  act(() => {
    btn.click();
    btn.click();
  });
  expect(onRestart).toHaveBeenCalledTimes(1);
});

it('says each stage in a status that is there before it is sent, and gives the focus back to Close once Restart is gone (t-10983)', async () => {
  let done: () => void = () => {};
  act(() => root.render(<RestartMachine machine={machine} onRestart={() => new Promise<void>((resolve) => { done = resolve; })} onClose={() => {}} />));
  const status = () => document.querySelector('[data-restart-machine] [role=status]');
  const before = status();
  expect(before).not.toBeNull();
  expect(before?.textContent).toBe('');
  button('Restart')?.focus();
  await act(async () => { button('Restart')?.click(); });
  await act(async () => { done(); });
  expect(status()).toBe(before);
  expect(status()?.textContent).toBe(t('machine-restart-waiting'));
  expect(document.activeElement).toBe(button('Close'));
});
