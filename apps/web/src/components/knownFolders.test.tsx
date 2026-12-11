// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { DirectoryListing } from '../net/directory';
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

// t-6195 (#1269): a known folder that is gone on its machine is never filled in, is listed last and marked, and Browse on it opens the
// nearest folder above it.
describe('Start an agent: a known folder that is gone', () => {
  const gone = () => ({ code: 'protocol.invalid_message', params: { field: 'directory.path' } });
  const listing = (path: string): DirectoryListing => ({ path, parent: '/', entries: [], truncated: false });
  async function start(paths: readonly string[], list: (node: string, path: string) => Promise<DirectoryListing>, missingProjects?: string[], initialPath?: string) {
    const machines: MachineModel[] = [{ id: 'm1', name: 'workstation', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...(missingProjects ? { missingProjects } : {}) }];
    const known: ProjectChoice[] = paths.map((path, i) => ({ node: 'm1', projectId: `p${i}`, label: `Checkout ${i + 1}`, path }));
    await act(async () => root.render(<StartAgent projects={known} machines={machines} list={list} onClose={() => {}} {...(initialPath ? { initialNode: 'm1', initialPath } : {})}
      inspect={async (_node, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
      loadKinds={async () => [{ kind: 'codex', name: 'Codex', installed: true }]} onStart={async () => undefined} />));
    await act(async () => {});
    const input = () => document.querySelector<HTMLInputElement>('input[aria-label="Working folder"]')?.value;
    const rows = () => [...document.querySelectorAll('[role=dialog] button')].filter((b) => b.textContent?.startsWith('Checkout ')).map((b) => b.textContent);
    return { input, rows };
  }

  it('fills in the next known folder when the machine cannot open the first, and lists the first last, marked', async () => {
    const list = vi.fn(async (_node: string, path: string) => (path === '/work/old' ? Promise.reject(gone()) : listing(path)));
    const { input, rows } = await start(['/work/old', '/work/new'], list);
    expect(input()).toBe('/work/new');
    expect(rows()).toEqual(['Checkout 2/work/new', 'Checkout 1/work/oldNot found']);
    expect(list).toHaveBeenCalledWith('m1', '/work/old');
  });

  it("never fills in a folder the machine reported missing at its start, and asks nothing about it", async () => {
    const list = vi.fn(async (_node: string, path: string) => listing(path));
    const { input, rows } = await start(['/work/old', '/work/new'], list, ['/work/old']);
    expect(input()).toBe('/work/new');
    expect(rows()).toEqual(['Checkout 2/work/new', 'Checkout 1/work/oldNot found']);
    expect(list).not.toHaveBeenCalledWith('m1', '/work/old');
  });

  it('keeps the folder filled in when the refusal says nothing about the folder', async () => {
    const list = vi.fn(async () => Promise.reject({ code: 'auth.forbidden', params: {} }));
    const { input, rows } = await start(['/work/old', '/work/new'], list);
    expect(input()).toBe('/work/old');
    expect(rows()).toEqual(['Checkout 1/work/old', 'Checkout 2/work/new']);
  });

  it('keeps the folder the window was opened on, marked, rather than put another project in its place', async () => {
    const list = vi.fn(async (_node: string, path: string) => (path === '/work/old' ? Promise.reject(gone()) : listing(path)));
    const { input, rows } = await start(['/work/new', '/work/old'], list, undefined, '/work/old');
    expect(input()).toBe('/work/old');
    expect(rows()).toEqual(['Checkout 1/work/new', 'Checkout 2/work/oldNot found']);
  });

  it('leaves the field empty when every known folder is gone', async () => {
    const list = vi.fn(async () => Promise.reject(gone()));
    const { input } = await start(['/work/a', '/work/b'], list);
    expect(input()).toBe('');
    expect(list).toHaveBeenCalledTimes(2);
  });

  it('Browse on a folder that is gone opens the nearest folder above it and says why', async () => {
    const list = vi.fn(async (_node: string, path: string) => (path.startsWith('/work/old') ? Promise.reject(gone()) : listing(path)));
    await start([], list);
    const field = document.querySelector<HTMLInputElement>('input[aria-label="Working folder"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, '/work/old/deep');
      field.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const browse = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Browse folders')!;
    await act(async () => { browse.click(); });
    expect(list.mock.calls.map((c) => c[1])).toEqual(['/work/old/deep', '/work/old', '/work']);
    expect(document.querySelector('[role=dialog] code')?.textContent).toBe('/work');
    expect(document.querySelector('[data-start-browse-nearest]')?.textContent)
      .toBe('/work/old/deep could not be opened on this machine, so the nearest folder above it is shown.');
  });
});
