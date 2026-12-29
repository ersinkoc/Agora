// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { languageReady, setLanguage } from '../i18n';
import type { MachineModel } from '../net/view';
import type { UpdateActions } from '../net/nodeUpdate';
import type { AgentUpdates } from './MachineAgentUpdates';
import { NetworkView } from './NetworkView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement, root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const m = (id: string, online = true): MachineModel => ({ id, name: id, os: 'linux', online, agentsRunning: 0, lastSeenMs: 1_800_000_000_000, build: '0.3.100' });
const settle = () => act(async () => { await Promise.resolve(); await Promise.resolve(); await Promise.resolve(); });

it('loads agent program views only in Updates and only for connected machines', async () => {
  const kinds: string[] = [], versions: string[] = [];
  const updates: AgentUpdates = {
    loadKinds: async node => { kinds.push(node); return [{ kind: 'claude-code', name: 'Claude Code', installed: true }]; },
    loadVersions: async node => { versions.push(node); return { versions: [{ kind: 'claude-code', detectedVersion: '2.0' }] }; },
  };
  const draw = (page: boolean, live = true) => act(() => root.render(<NetworkView machines={[m('alpha'), m('beta'), m('away', false)]} agents={[]} hubName="test" live={live} fleetLines agentUpdates={updates}
    list={{ head: () => null, updates: page, body: (_, body) => body }} />));
  draw(false); await settle(); expect(kinds).toEqual([]); expect(versions).toEqual([]);
  draw(true); await settle();
  expect(kinds.sort()).toEqual(['alpha', 'beta']); expect(versions.sort()).toEqual(['alpha', 'beta']);
  expect(host.querySelector('[data-fleet-agent-update=away]')?.textContent).toContain('Last received facts');
  draw(false); await settle();
  expect(host.querySelector('[data-fleet-updates]')).toBeNull();
});

it('keeps the existing external fleet-agent action as the single displayed owner', async () => {
  act(() => root.render(<NetworkView machines={[m('alpha'), m('beta')]} agents={[]} hubName="test" fleetLines
    list={{ head: () => null, updates: true, agentsAction: <button data-existing-agent-action>Update agents</button>, body: (_, body) => body }} />));
  await settle();
  expect(host.querySelectorAll('[data-existing-agent-action]')).toHaveLength(1);
  expect(host.querySelectorAll('[data-fleet-machine-update]')).toHaveLength(2);
  expect(host.querySelector('[data-fleet-machine-update=alpha] a')?.getAttribute('href')).toBe('#/machines/alpha/updates');
});

it.each([
  ['en', 'Details', 'Update'],
  ['tr', 'Ayrıntılar', 'Güncelle'],
] as const)('starts %s accessible names with their visible words and distinguishes machines offering the same version', async (language, detailsWord, updateWord) => {
  setLanguage(language);
  await languageReady();
  const target = 'x86_64-unknown-linux-gnu';
  let updateCalls = 0;
  const updates: UpdateActions = {
    releases: async () => ({ hubVersion: '0.3.50', releases: [{
      version: '0.3.50', channel: 'stable', manifest: new TextEncoder().encode('{"version":"0.3.50"}'),
      targets: [{ target, file: 'agora-linux', size: 3, sha256: 'a'.repeat(64) }],
    }] }),
    update: async () => { updateCalls++; },
  };
  const machines = ['alpha', 'beta'].map(id => ({ ...m(id), build: '0.3.49', takesUpdates: true, updateChannel: 'stable', releaseTarget: target }));
  act(() => root.render(<NetworkView machines={machines} agents={[]} hubName="test" fleetLines updates={updates}
    list={{ head: () => null, updates: true, body: (_, body) => body }} />));
  await vi.waitFor(() => expect(host.querySelectorAll('[data-fleet-machine-update] button')).toHaveLength(2));
  const updateNames: string[] = [], detailsNames: string[] = [];
  for (const id of ['alpha', 'beta']) {
    const row = host.querySelector(`[data-fleet-machine-update=${id}]`)!;
    const update = row.querySelector<HTMLButtonElement>('button')!;
    const details = row.querySelector<HTMLAnchorElement>('.machine-updates-page__details')!;
    const updateName = update.getAttribute('aria-label')!;
    const detailsName = details.getAttribute('aria-label')!;
    expect(update.textContent).toBe(updateWord);
    expect(details.querySelector('span')?.textContent).toBe(detailsWord);
    expect(updateName.startsWith(updateWord)).toBe(true);
    expect(detailsName.startsWith(detailsWord)).toBe(true);
    expect(updateName).toContain(id);
    expect(detailsName).toContain(id);
    expect(updateName).toContain('0.3.50');
    updateNames.push(updateName); detailsNames.push(detailsName);
  }
  expect(new Set(updateNames).size).toBe(2);
  expect(new Set(detailsNames).size).toBe(2);
  expect(updateCalls).toBe(0);
});
