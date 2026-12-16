// @vitest-environment jsdom
// ADR-0019 Amendment D (t-6297 D5): the restart dialog says what happens to the machine's agents, sends only on Restart, follows the
// machine away and back (a newer link), and says a refusal in words, with the wait the machine asked for.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError } from '../net/live';
import { NODE_RESTART_CAPABILITY, RESTART_BACK_WITHIN_MS, restartable } from '../net/nodeRestart';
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
