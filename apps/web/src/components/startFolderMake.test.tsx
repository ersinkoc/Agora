// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { CommandError } from '../net/live';
import type { MachineModel } from '../net/view';
import type { DirectoryListing } from '../net/directory';
import { CloneBoard, FOLDER_CREATE_CAPABILITY, GIT_CLONE_CAPABILITY, type FolderActions } from '../net/repoClone';
import { StartAgent } from './StartAgent';

// ADR-0171 (t-5890 step 3): "New folder…" in the folder browser and "Clone a repository" in the Start an agent dialog.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const both = [FOLDER_CREATE_CAPABILITY, GIT_CLONE_CAPABILITY];
const machine = (capabilities: string[]): MachineModel[] => [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, capabilities }];
const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;
const button = (text: string) => [...win().querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
const plus = () => win().querySelector<HTMLButtonElement>('[data-folder-browser] button[aria-label="New folder…"]') ?? undefined;
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
const type = (el: HTMLInputElement | null | undefined, value: string) => {
  if (!el) throw new Error('missing input');
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
};
const labelled = (label: string) => [...win().querySelectorAll('label')].find((l) => l.textContent?.startsWith(label))?.querySelector('input') as HTMLInputElement | undefined;

const listing = (path: string): DirectoryListing => ({ path, parent: '/home/a', entries: [{ name: 'shop', isGit: true }], truncated: false });

async function open(capabilities: string[], folders: FolderActions) {
  const inspect = vi.fn(async (_n: string, path: string) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }));
  const list = vi.fn(async (_n: string, path: string) => listing(path || '/home/a'));
  act(() => root.render(<StartAgent projects={[]} machines={machine(capabilities)} loadKinds={async () => []} inspect={inspect} list={list} folders={folders}
    onStart={async () => undefined} onClose={() => {}} />));
  await flush();
  return { inspect, list };
}

describe('a new folder and a clone from the start window (ADR-0171)', () => {
  it('shows neither choice for a machine that does not offer them', async () => {
    await open([], { makeFolder: vi.fn(), clone: vi.fn(), board: new CloneBoard() });
    expect(button('Clone a repository')).toBeUndefined();
    click(button('Browse'));
    await flush();
    expect(plus()).toBeUndefined();
  });

  it('makes a folder in the folder being browsed and opens it, and says why one was refused', async () => {
    const makeFolder = vi.fn(async (_n: string, parent: string, name: string) => {
      if (name === 'shop') throw new CommandError('files.folder_exists', { path: `${parent}/${name}` });
      return `${parent}/${name}`;
    });
    const { list } = await open([FOLDER_CREATE_CAPABILITY], { makeFolder });
    expect(button('Clone a repository')).toBeUndefined();
    click(button('Browse'));
    await flush();
    click(plus());
    type(win().querySelector('[data-new-folder] input'), 'shop');
    click(button('Make folder'));
    await flush();
    expect(win().querySelector('[data-new-folder] [role=alert]')?.textContent).toContain('/home/a/shop');
    type(win().querySelector('[data-new-folder] input'), 'new-app');
    click(button('Make folder'));
    await flush();
    expect(makeFolder).toHaveBeenLastCalledWith('n1', '/home/a', 'new-app');
    expect(list).toHaveBeenLastCalledWith('n1', '/home/a/new-app');
    expect(win().querySelector('[data-new-folder]')).toBeNull();
  });

  it('clones into the browsed folder, shows its progress, and goes on with the new folder chosen', async () => {
    const board = new CloneBoard();
    const clone = vi.fn(async (node: string) => { board.started(node, 'cl-1', '/home/a/repo'); return { cloneId: 'cl-1', path: '/home/a/repo' }; });
    const cancelClone = vi.fn(async () => {});
    const { inspect } = await open(both, { clone, cancelClone, board });
    click(button('Browse'));
    await flush();
    click(button('Clone a repository'));
    expect(labelled('Into the folder')?.value).toBe('/home/a');
    type(labelled('Repository address'), 'owner/repo');
    expect(labelled('Folder name')?.placeholder).toBe('repo');
    type(labelled('Branch'), 'main');
    click(button('Clone'));
    await flush();
    expect(clone).toHaveBeenCalledWith('n1', { address: 'owner/repo', parent: '/home/a', name: '', branch: 'main', submodules: false });
    act(() => board.progress({ nodeId: 'n1', cloneId: 'cl-1', line: 'Receiving objects:  42%', percent: 42 }));
    expect(win().querySelector('[role=progressbar]')?.getAttribute('aria-valuenow')).toBe('42');
    expect(win().querySelector('[data-clone-progress] code')?.textContent).toBe('Receiving objects:  42%');
    expect(button('Cancel the clone')).toBeDefined();
    act(() => board.finished({ nodeId: 'n1', cloneId: 'cl-1', path: '/home/a/repo', address: 'https://github.com/owner/repo.git' }));
    await flush();
    expect(inspect).toHaveBeenLastCalledWith('n1', '/home/a/repo', false);
    expect(win().querySelector('[data-clone-repo]')).toBeNull();
  });

  it('says a refused address and a failed clone in words, and can be cancelled', async () => {
    const board = new CloneBoard();
    let n = 0;
    const clone = vi.fn(async (node: string, ask: { address: string }) => {
      if (ask.address.includes('@')) throw new CommandError('git.clone_address', { reason: 'userinfo' });
      const id = `cl-${++n}`;
      board.started(node, id, '/home/a/r');
      return { cloneId: id, path: '/home/a/r' };
    });
    const cancelClone = vi.fn(async (node: string, id: string) => { board.finished({ nodeId: node, cloneId: id, errorCode: 'git.clone_failed', detail: 'cancelled' }); });
    await open(both, { clone, cancelClone, board });
    click(button('Clone a repository'));
    type(labelled('Into the folder'), '/home/a');
    type(labelled('Repository address'), 'https://tok@github.com/o/r');
    click(button('Clone'));
    await flush();
    const said = win().querySelector('[data-clone-repo] [role=alert]')?.textContent ?? '';
    expect(said).not.toBe('');
    expect(said).not.toContain('git.clone_address');
    type(labelled('Repository address'), 'o/r');
    click(button('Clone'));
    await flush();
    click(button('Cancel the clone'));
    await flush();
    expect(cancelClone).toHaveBeenCalledWith('n1', 'cl-1');
    expect(win().querySelector('[data-clone-repo] [role=alert]')?.textContent).toContain('cancelled');
    expect(button('Try again')).toBeDefined();
  });

  it('opens a clone still running after a reload with its Stop, and forgets one that ended unseen (t-6143)', async () => {
    const kept = new Map<string, string>();
    const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => { kept.set(k, v); }, removeItem: (k: string) => { kept.delete(k); } };
    new CloneBoard(store, 'k').started('n1', 'cl-7', '/home/a/r', { address: 'o/r', parent: '/home/a', name: 'r', branch: '', submodules: false });
    const board = new CloneBoard(store, 'k');
    const cancelClone = vi.fn(async () => { throw new CommandError('auth.forbidden', { action: 'RepoCloneCancel' }); });
    await open(both, { clone: vi.fn(), cancelClone, board });
    expect(win().querySelector('[data-clone-repo]')).not.toBeNull();
    expect(labelled('Repository address')?.value).toBe('o/r');
    expect(win().querySelector('[data-clone-progress]')).not.toBeNull();
    click(button('Cancel the clone'));
    await flush();
    expect(cancelClone).toHaveBeenCalledWith('n1', 'cl-7');
    expect(win().querySelector('[data-clone-progress]')).toBeNull();
    expect(board.running('n1')).toBeUndefined();
    expect(kept.has('k')).toBe(false);
  });

  it('ignores rapid double-click when making a new folder (F516919)', async () => {
    let resolveMake!: (path: string) => void;
    const makeFolder = vi.fn(() => new Promise<string>((r) => { resolveMake = r; }));
    await open(both, { makeFolder, clone: vi.fn(), board: new CloneBoard() });
    click(button('Browse'));
    await flush();
    click(plus());
    const form = win().querySelector('[data-new-folder]') as HTMLElement;
    type(form.querySelector('input'), 'docs');
    const makeBtn = form.querySelector('button[type="button"]') as HTMLButtonElement;
    act(() => {
      makeBtn.click();
      makeBtn.click();
    });
    expect(makeFolder).toHaveBeenCalledTimes(1);
    resolveMake('/home/a/docs');
    await flush();
  });

  it('ignores rapid double-click when cloning a repository (F516934)', async () => {
    const clone = vi.fn(() => new Promise<never>(() => {}));
    await open(both, { clone, board: new CloneBoard() });
    click(button('Browse'));
    await flush();
    click(button('Clone a repository'));
    type(labelled('Repository address'), 'o/r');
    const cloneBtn = button('Clone')!;
    act(() => {
      cloneBtn.click();
      cloneBtn.click();
    });
    expect(clone).toHaveBeenCalledTimes(1);
  });
});

// t-19464: a folder refused for this person's role does not stay at the window's foot beside the clone's own refusal.
describe('a refused folder and the clone tab', () => {
  it('takes the folder\'s refusal away when the clone tab opens', async () => {
    const inspect = vi.fn(async () => { throw new CommandError('auth.forbidden', { action: 'DirectoryInspect' }); });
    act(() => root.render(<StartAgent projects={[]} machines={machine(both)} loadKinds={async () => []} inspect={inspect} list={async (_n, path) => listing(path || '/home/a')}
      folders={{ makeFolder: vi.fn(), clone: vi.fn(), board: new CloneBoard() }} onStart={async () => undefined} onClose={() => {}} />));
    await flush();
    const field = win().querySelector<HTMLInputElement>('input[aria-label="Working folder"]');
    type(field, '/srv/theirs');
    act(() => { field!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    await flush();
    expect(win().textContent).toContain('Your role does not let you choose this folder.');
    click(button('Clone a repository'));
    await flush();
    expect(win().textContent).not.toContain('Your role does not let you choose this folder.');
  });
});
