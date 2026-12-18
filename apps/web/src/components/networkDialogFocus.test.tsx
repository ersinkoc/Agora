// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { t } from '../i18n';
import { setAutoTakeoverHost } from '../net/autoTakeover';
import { setHubRelease } from '../net/hubRelease';
import { NODE_RESTART_CAPABILITY } from '../net/nodeRestart';
import type { UpdateActions } from '../net/nodeUpdate';
import type { MachineModel } from '../net/view';
import { NetworkView } from './NetworkView';

let host: HTMLDivElement;
let root: Root;
const target = 'x86_64-unknown-linux-gnu';
const machine: MachineModel = {
  id: 'm1', name: 'Laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1,
  build: '0.3.49', takesUpdates: true, updateChannel: 'stable', releaseTarget: target, capabilities: [NODE_RESTART_CAPABILITY, 'workspaces.v1'],
};
const offline = { ...machine, online: false };
const updates: UpdateActions = {
  releases: async () => ({ hubVersion: '0.3.50', releases: [{
    version: '0.3.50', channel: 'stable', manifest: new TextEncoder().encode('{"version":"0.3.50"}'),
    targets: [{ target, file: 'agora-linux', size: 3, sha256: 'a'.repeat(64) }],
  }] }),
  update: async () => {},
};

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setAutoTakeoverHost(undefined);
  setHubRelease(undefined);
});

const findButton = (text: string) => [...host.querySelectorAll('button')].find(button => button.textContent?.trim() === text);
const closeDialog = () => {
  const dialog = document.querySelector('[role=alertdialog]')!;
  act(() => dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
  expect(dialog.isConnected).toBe(false);
};

it.each([
  { name: 'Update', label: () => t('machine-update-menu', { version: '0.3.50' }) },
  { name: 'Restart', label: () => t('machine-restart-menu') },
  { name: 'Clean up', label: () => t('machine-clean-up') },
])('returns $name focus to the machine when it goes offline and its action disappears', async ({ label }) => {
  const restart = async () => {};
  const workspaces = { list: async () => [], clean: async () => [] };
  const view = (current: MachineModel) => <NetworkView machines={[current]} agents={[]} hubName="hub"
    focus={machine.id} now={1} restart={restart} updates={updates} workspaces={workspaces} />;
  act(() => root.render(view(machine)));
  await vi.waitFor(() => expect(findButton(label())).toBeDefined());
  const opener = findButton(label())!;
  opener.focus();
  act(() => opener.click());
  expect(document.querySelector('[role=alertdialog]')).not.toBeNull();

  act(() => root.render(view(offline)));
  expect(opener.isConnected).toBe(false);
  closeDialog();
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('article')));
});

it('returns Forget focus to Machines when the machine disappears while the question is open', async () => {
  const forget = async () => new Map<string, string | undefined>();
  const view = (machines: MachineModel[]) => <NetworkView machines={machines} agents={[]} hubName="hub"
    focus={machine.id} now={1} onForget={forget} />;
  act(() => root.render(view([offline])));
  const opener = findButton(t('forget-machine-action'))!;
  opener.focus();
  act(() => opener.click());
  act(() => root.render(view([])));
  expect(opener.isConnected).toBe(false);
  closeDialog();
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('.machines')));
});

it('returns Fleet Update focus to Machines after the number of offers shrinks', async () => {
  const view = (machines: MachineModel[]) => <NetworkView machines={machines} agents={[]} hubName="hub" now={1} updates={updates} />;
  act(() => root.render(view([machine, { ...machine, id: 'm2' }])));
  const label = t('fleet-update-open');
  await vi.waitFor(() => expect(findButton(label)).toBeDefined());
  const opener = findButton(label)!;
  opener.focus();
  act(() => opener.click());
  act(() => root.render(view([machine, { ...offline, id: 'm2' }])));
  await vi.waitFor(() => expect(opener.isConnected).toBe(false));
  closeDialog();
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('.machines')));
});

it('returns Update Everything focus to Machines when the release banner disappears', async () => {
  const everything = { ...updates, keep: async () => {}, restartHub: async () => '0.3.50' };
  const release = { list: async () => ({}), keep: async () => {} };
  setHubRelease(release, { available: '0.3.50', hubVersion: '0.3.49', phase: 'idle' });
  act(() => root.render(<NetworkView machines={[{ ...machine, hubLocal: true }]} agents={[]} hubName="hub" now={1} updates={everything} />));
  const opener = findButton(t('everything-open'))!;
  opener.focus();
  act(() => opener.click());
  act(() => setHubRelease(undefined));
  expect(opener.isConnected).toBe(false);
  closeDialog();
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('.machines')));
});

it('returns automatic takeover focus to Machines when its settings strip disappears', async () => {
  setAutoTakeoverHost({ access: { set: async () => undefined }, record: {
    takeoverHubNodeId: 'hub', autoTakeoverUntilMs: 1000, takeoverSignature: new Uint8Array(64),
    takeoverMembers: [{ nodeId: 'm1', candidate: true }, { nodeId: 'm2', candidate: true }],
  } });
  act(() => root.render(<NetworkView machines={[machine]} agents={[]} hubName="hub" now={1} />));
  const opener = findButton(t('auto-takeover-turn-off'))!;
  opener.focus();
  act(() => opener.click());
  act(() => setAutoTakeoverHost(undefined));
  expect(opener.isConnected).toBe(false);
  act(() => document.querySelector<HTMLButtonElement>('[data-auto-takeover-cancel]')!.click());
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('.machines')));
});
