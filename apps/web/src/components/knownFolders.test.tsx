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
    const browse = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Browse')!;
    await act(async () => { browse.click(); });
    expect(list.mock.calls.map((c) => c[1])).toEqual(['/work/old/deep', '/work/old', '/work']);
    expect(document.querySelector('[data-folder-browser] [aria-current=location]')?.textContent).toBe('work');
    expect(field.value).toBe('/work'); // the field names the folder shown
    expect(document.querySelector('[data-start-browse-nearest]')?.textContent)
      .toBe('/work/old/deep could not be opened on this machine, so the nearest folder above it is shown.');
  });
});

// ADR-0157 Amendment B: the owner's Forget on a known folder row: at once for one marked Not found, after a question for any other; a
// window without it (a member's) shows no × there.
describe('Start an agent: forgetting a known folder', () => {
  const gone = () => ({ code: 'protocol.invalid_message', params: { field: 'directory.path' } });
  async function start(forgetFolder?: (node: string, path: string) => Promise<string | undefined>) {
    const machines: MachineModel[] = [{ id: 'm1', name: 'workstation', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, missingProjects: ['/work/old'] }];
    const known: ProjectChoice[] = ['/work/old', '/work/new'].map((path, i) => ({ node: 'm1', projectId: `p${i}`, label: `Checkout ${i + 1}`, path }));
    await act(async () => root.render(<StartAgent projects={known} machines={machines} onClose={() => {}} {...(forgetFolder ? { forgetFolder } : {})}
      list={async (_n, path) => (path === '/work/old' ? Promise.reject(gone()) : { path, parent: '/', entries: [], truncated: false })}
      inspect={async (_node, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
      loadKinds={async () => [{ kind: 'codex', name: 'Codex', installed: true }]} onStart={async () => undefined} />));
    await act(async () => {});
  }
  const rows = () => [...document.querySelectorAll('[role=dialog] button')].filter((b) => b.textContent?.startsWith('Checkout ')).map((b) => b.textContent);
  const cross = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="Forget ${label}"]`);
  const forget = (label: string) => act(async () => { cross(label)?.click(); });
  const press = (name: string) => act(async () => { [...document.body.querySelectorAll('button')].find((b) => b.textContent === name)?.click(); });

  it('forgets a folder marked Not found at once, and the row leaves the list', async () => {
    const forgetFolder = vi.fn(async () => undefined);
    await start(forgetFolder);
    expect(rows()).toEqual(['Checkout 2/work/new', 'Checkout 1/work/oldNot found']);
    await forget('Checkout 1');
    expect(forgetFolder).toHaveBeenCalledExactlyOnceWith('m1', '/work/old');
    expect(rows()).toEqual(['Checkout 2/work/new']);
  });

  it('asks first for a folder that is not marked, and Keep forgets nothing', async () => {
    const forgetFolder = vi.fn(async () => undefined);
    await start(forgetFolder);
    await forget('Checkout 2');
    expect(forgetFolder).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain('It is listed again when its machine reports it.');
    await press('Keep');
    expect(forgetFolder).not.toHaveBeenCalled();
    expect(rows()).toHaveLength(2);
    await forget('Checkout 2');
    await act(async () => { [...document.body.querySelectorAll<HTMLButtonElement>('.kit-dialog__actions button')].find((b) => b.textContent === 'Forget')?.click(); });
    expect(forgetFolder).toHaveBeenCalledExactlyOnceWith('m1', '/work/new');
    expect(rows()).toEqual(['Checkout 1/work/oldNot found']);
  });

  it('says why when the hub refuses, and keeps the row', async () => {
    await start(async () => 'auth.forbidden');
    await forget('Checkout 1');
    expect(document.querySelector('[role=dialog] [role=alert]')?.textContent).toBe('Only the owner can forget a known folder.');
    expect(rows()).toHaveLength(2);
  });

  it('offers no Forget in a window without it', async () => {
    await start();
    expect(cross('Checkout 1')).toBeNull();
    expect(document.body.textContent).not.toContain('Forget');
    expect(rows()).toHaveLength(2);
  });
});

describe('Add a project: forgetting a known folder', () => {
  it('asks first (the dialog marks no folder Not found), then forgets it and the row leaves the list', async () => {
    const machines: MachineModel[] = [{ id: 'm1', name: 'workstation', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
    const known: ProjectChoice[] = ['/work/a', '/work/b'].map((path, i) => ({ node: 'm1', projectId: `p${i}`, label: `Checkout ${i + 1}`, path }));
    const forgetFolder = vi.fn(async () => undefined);
    const inspect = async (_n: string, path: string) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false });
    await act(async () => root.render(<AddProjectDialog adding={{ machines, known, inspect, forgetFolder }} onClose={() => {}} />));
    const rows = () => [...document.querySelectorAll('[role=dialog] button')].filter((b) => b.textContent?.startsWith('Checkout ')).map((b) => b.textContent);
    await act(async () => { document.querySelector<HTMLButtonElement>('button[aria-label="Forget Checkout 1"]')?.click(); });
    expect(forgetFolder).not.toHaveBeenCalled();
    await act(async () => { [...document.body.querySelectorAll<HTMLButtonElement>('.kit-dialog__actions button')].find((b) => b.textContent === 'Forget')?.click(); });
    expect(forgetFolder).toHaveBeenCalledExactlyOnceWith('m1', '/work/a');
    expect(rows()).toEqual(['Checkout 2/work/b']);
  });

  it('ignores rapid double-click when forgetting a gone known folder (F516935)', async () => {
    const forgetFolder = vi.fn(async () => new Promise<string | undefined>(() => {}));
    const machines: MachineModel[] = [{ id: 'm1', name: 'workstation', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, missingProjects: ['/work/gone'] }];
    const known: ProjectChoice[] = [{ node: 'm1', projectId: 'p0', label: 'Checkout 1', path: '/work/gone' }];
    const inspect = async (_n: string, path: string) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false });
    await act(async () => root.render(<StartAgent projects={known} machines={machines} inspect={inspect} onClose={() => {}}
      loadKinds={async () => [{ kind: 'codex', name: 'Codex', installed: true }]} onStart={async () => undefined}
      forgetFolder={forgetFolder} />));
    const btn = document.querySelector<HTMLButtonElement>('button[aria-label="Forget Checkout 1"]')!;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(forgetFolder).toHaveBeenCalledTimes(1);
  });
});
