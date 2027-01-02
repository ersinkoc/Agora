// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { MachineModel } from '../net/view';
import { AddProjectDialog, type ProjectAdding } from './SidebarProjects';
import { StartAgent } from './StartAgent';
import { Focus } from '../pages/Focus';
import { PhoneAgent } from '../phone/PhoneAgent';

// t-19136 F1: a person who is not the owner reads that no project is given to them only when they have no machine at all. One whose
// project's machine is off just now reads that no machine is online, as the owner does, and is not sent to bother the owner.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const offline: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: false, agentsRunning: 0, lastSeenMs: 0 }];
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const text = () => document.body.textContent ?? '';

async function start(machines: MachineModel[], guest: boolean) {
  act(() => root.render(<StartAgent projects={[]} machines={machines} guest={guest} loadKinds={async () => []}
    inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={async () => undefined} onClose={() => {}} />));
  await flush();
}

async function add(machines: MachineModel[], guest: boolean) {
  const adding: ProjectAdding = { machines, known: [], inspect: async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }) };
  act(() => root.render(<AddProjectDialog adding={adding} guest={guest} onClose={() => {}} />));
  await flush();
}

describe('the dialogs of a person who is not the owner, with nothing to offer', () => {
  for (const [name, open] of [['Start an agent', start], ['Add a project', add]] as const) {
    it(`${name}: no machine at all says that no project was given to them`, async () => {
      await open([], true);
      expect(text()).toContain(t('start-guest-none'));
      expect(text()).not.toContain(t('start-no-machines'));
    });
    it(`${name}: their machine off just now says that no machine is online`, async () => {
      await open(offline, true);
      expect(text()).toContain(t('start-no-machines'));
      expect(text()).not.toContain(t('start-guest-none'));
    });
    it(`${name}: the owner keeps the words of before`, async () => {
      await open([], false);
      expect(text()).toContain(t('start-no-machines'));
      expect(text()).not.toContain(t('start-guest-none'));
    });
  }
});

// t-19464: the phone and the agent's full page say what a pane says when an agent is gone for a person who is not the owner.
describe('an agent that is not there, for a person who is not the owner', () => {
  for (const guest of [false, true]) {
    const want = guest ? t('layout-gone-or-access') : t('focus-not-found');
    it(`the full page says ${guest ? 'the right may be taken' : 'it is gone'}`, () => {
      act(() => root.render(<Focus agent={undefined} guest={guest} onBack={() => {}} />));
      expect(text()).toContain(want);
    });
    it(`the phone says ${guest ? 'the right may be taken' : 'it is gone'}`, () => {
      act(() => root.render(<PhoneAgent agent={undefined} agents={[]} machines={[]} approvals={[]} guest={guest} onResolve={() => true} onOpen={() => {}} onBack={() => {}} />));
      expect(text()).toContain(want);
    });
  }
});
