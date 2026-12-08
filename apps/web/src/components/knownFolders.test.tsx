// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { MachineModel, ProjectChoice } from '../net/view';
import { AddProjectDialog, type ProjectAdding } from './SidebarProjects';
import { StartAgent } from './StartAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let host: HTMLElement;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

async function open(dialog: 'Start an agent' | 'Add a project', os: string, paths: readonly string[]) {
  const machines: MachineModel[] = [{ id: 'm1', name: 'workstation', os, online: true, agentsRunning: 0, lastSeenMs: 0 }];
  const known: ProjectChoice[] = paths.map((path, i) => ({ node: 'm1', projectId: `p${i}`, label: `Checkout ${i + 1}`, path }));
  const inspect = vi.fn<ProjectAdding['inspect']>(async (_node, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }));
  const onClose = () => {};
  await act(async () => root.render(dialog === 'Start an agent'
    ? <StartAgent projects={known} machines={machines} inspect={inspect} onClose={onClose}
        loadKinds={async () => [{ kind: 'codex', name: 'Codex', installed: true }]} onStart={async () => undefined} />
    : <AddProjectDialog adding={{ machines, known, inspect }} onClose={onClose} />));
  const box = document.querySelector('[role=dialog]');
  if (!box) throw new Error('folder dialog did not open');
  return { inspect, buttons: [...box.querySelectorAll('button')].filter((b) => b.textContent?.startsWith('Checkout ')) };
}

for (const dialog of ['Start an agent', 'Add a project'] as const) {
  describe(`${dialog}: known folders`, () => {
    it('can select either of two distinct Linux folders whose names differ by case', async () => {
      const { inspect, buttons } = await open(dialog, 'linux', ['/work/Shop', '/work/shop']);
      expect(buttons.map((b) => b.textContent)).toEqual(['Checkout 1/work/Shop', 'Checkout 2/work/shop']);
      await act(async () => { buttons[1]?.click(); });
      expect(inspect).toHaveBeenCalledExactlyOnceWith('m1', '/work/shop', false);
    });

    it('lists equivalent Windows spellings once, keeping the first path verbatim', async () => {
      const path = 'D:\\work\\Shop';
      const { inspect, buttons } = await open(dialog, 'windows', [path, 'd:/work/shop/', '\\\\?\\D:\\WORK\\SHOP']);
      expect(buttons.map((b) => b.textContent)).toEqual([`Checkout 1${path}`]);
      await act(async () => { buttons[0]?.click(); });
      expect(inspect).toHaveBeenCalledExactlyOnceWith('m1', path, false);
    });
  });
}
